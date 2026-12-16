export interface RepoInfo {
  root: string;
  head: string;
  branch: string;
  /**
   * The review branch to start on: the canonical ref HEAD is on, else the repo's
   * default branch. Null when the repo has no branches at all.
   */
  reviewBranchRef: string | null;
  /**
   * What the review branch is held against until `M-x compare` picks another base: the
   * branch it tracks, else the repo's default branch. Null when there is neither.
   */
  reviewBaseRef: string | null;
  isDirty: boolean;
}

/**
 * The branch under review — the app's own notion of "checked out", used as the target
 * of a branch comparison and as the history the commit picker offers. Selecting one
 * never touches the real checkout, index or working tree, so a branch nobody has
 * checked out reviews exactly like the current one.
 */
export interface ReviewBranch {
  /** Canonical ref (`refs/heads/x`, `refs/remotes/origin/x`). */
  ref: string;
  /** Shorthand, for display. */
  display: string;
}

/**
 * Display shorthand of a canonical ref: `refs/heads/x` → `x`,
 * `refs/remotes/origin/x` → `origin/x`. Mirrors `branches::shorthand` in Rust, for the
 * one case the backend doesn't hand us a `BranchInfo`: seeding the review branch from
 * `RepoInfo.reviewBranchRef`.
 */
export function branchShorthand(ref: string): string {
  for (const prefix of ["refs/heads/", "refs/remotes/"]) {
    if (ref.startsWith(prefix)) return ref.slice(prefix.length);
  }
  return ref;
}

export interface RememberedRepo {
  path: string;
  name: string;
  lastOpenedAt: number;
  isWorktree?: boolean;
}

export interface ProjectEntry {
  path: string;
  name: string;
  displayPath: string;
  recent: boolean;
  lastOpenedAt: number | null;
  isWorktree: boolean;
}

export interface ProjectMatch {
  path: string;
  name: string;
  displayPath: string;
  recent: boolean;
  lastOpenedAt: number | null;
  isWorktree: boolean;
  score: number;
  /** Char indices in `displayPath` that matched the query. */
  indices: number[];
}

export interface SearchPathEntry {
  path: string;
  displayPath: string;
  maxDepth: number;
  projectCount: number;
}

export interface ProjectLibrary {
  recent: ProjectEntry[];
  discovered: ProjectEntry[];
  searchPaths: SearchPathEntry[];
  lastScannedAt: number | null;
}

export interface CleanupProjectsResult {
  removedRecent: number;
  removedDiscovered: number;
  library: ProjectLibrary;
}

/**
 * Which snapshot of the repository itself (worktree or a commit) is being read.
 * Also carried as the `origin` of an external dependency buffer.
 */
export type RepoRevision =
  | { kind: "worktree" }
  | { kind: "commit"; oid: string };

/**
 * Where a read-only external dependency file is loaded from (always validated by the
 * backend against discovered dependency roots for the repository).
 */
export type ExternalRoot =
  | { kind: "dir"; path: string }
  | { kind: "archive"; archive: string }
  | { kind: "javap"; archive: string };

/**
 * Which snapshot of the repo project mode is reading. `worktree` is the checkout on
 * disk; `commit` is a resolved commit's tree — so opening a file from a
 * `master...feature` diff shows *that branch's* content, not whatever is checked out;
 * `external` is a read-only dependency file opened via go-to-definition from `origin`.
 */
export type ProjectSource =
  | { kind: "worktree" }
  | { kind: "commit"; oid: string }
  | { kind: "external"; root: ExternalRoot; origin: RepoRevision };

export const WORKTREE_SOURCE: ProjectSource = { kind: "worktree" };

export function isExternalSource(
  source: ProjectSource,
): source is Extract<ProjectSource, { kind: "external" }> {
  return source.kind === "external";
}

export function sameExternalRoot(a: ExternalRoot, b: ExternalRoot): boolean {
  if (a.kind !== b.kind) return false;
  return a.kind === "dir" ? a.path === (b as typeof a).path : a.archive === (b as typeof a).archive;
}

export function sameRevision(a: RepoRevision, b: RepoRevision): boolean {
  if (a.kind !== b.kind) return false;
  return a.kind === "worktree" || a.oid === (b as { kind: "commit"; oid: string }).oid;
}

export function sameSource(a: ProjectSource, b: ProjectSource): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "worktree") return true;
  if (a.kind === "commit" && b.kind === "commit") return a.oid === b.oid;
  if (a.kind === "external" && b.kind === "external") {
    return sameExternalRoot(a.root, b.root) && sameRevision(a.origin, b.origin);
  }
  return false;
}

export type BranchKind = "local" | "remote";

/**
 * One selectable ref in the branch-comparison picker. `name` is the canonical ref
 * (`refs/heads/x`, `refs/remotes/origin/x`) used in requests and persisted review
 * scopes; `display` is the shorthand shown to the reviewer.
 */
export interface BranchInfo {
  name: string;
  display: string;
  shortOid: string;
  kind: BranchKind;
  /** The branch HEAD currently points at. */
  isCurrent: boolean;
  /** The repo's inferred default branch (remote HEAD, else master, else main). */
  isDefault: boolean;
}

/**
 * One selectable commit in the commit picker. `oid` is the full 40-char id — diff
 * specs and review scopes carry it, never `shortOid`, so an abbreviation can never
 * split one commit's review in two.
 */
export interface CommitInfo {
  oid: string;
  shortOid: string;
  /** First line of the message. */
  summary: string;
  authorName: string;
  /** Author time, seconds since the epoch. */
  timestamp: number;
  parentCount: number;
  /** More than one parent — reviewed against the first. */
  isMerge: boolean;
  /** The commit HEAD points at. */
  isHead: boolean;
  /**
   * Branches, remote-tracking branches and tags pointing here — magit's decorations,
   * local branches first. Only filled by `listCommits`.
   */
  refs: Decoration[];
}

/**
 * Which part of the review branch's history the commits buffer lists — the commits it
 * introduced. Mirrors `commits::LogRange`.
 */
export type LogRange =
  /** `base..branch`: what the branch has that its base doesn't. */
  | { kind: "unmerged"; baseRef: string; baseName: string }
  /** The branch is its own base: its commits not yet on its upstream. */
  | { kind: "unpushed"; upstreamRef: string; upstreamName: string }
  /** The whole history: no base to hold it against, or nothing unpushed. */
  | { kind: "all" };

/** The canonical ref a range is held against, or null for the whole history. */
export function rangeBaseRef(range: LogRange): string | null {
  switch (range.kind) {
    case "unmerged":
      return range.baseRef;
    case "unpushed":
      return range.upstreamRef;
    case "all":
      return null;
  }
}

/** One page of the commits buffer and the range it was cut from. */
export interface CommitLog {
  range: LogRange;
  commits: CommitInfo[];
}

/** A ref pointing at a listed commit. */
export interface Decoration {
  /** Shorthand: `master`, `origin/master`, `v1.2`. */
  name: string;
  kind: "local" | "remote" | "tag";
}

/**
 * Review units of one comparison, bucketed by the diff buffer's precedence (flagged >
 * ignored > reviewed), so the three counts never overlap. Mirrors `coverage::Coverage`.
 */
export interface Coverage {
  total: number;
  reviewed: number;
  flagged: number;
  ignored: number;
}

/** One commit's review at a glance, for its row in the commits buffer. */
export interface CommitReview {
  oid: string;
  coverage: Coverage;
  /** Flag tags in the commit's scope. */
  flags: number;
  /** Flags carrying a note — fixes left for later. */
  notes: number;
}

/**
 * How much of a commit reviewing it as a whole would mark. Mirrors
 * `whole_commit::WholeCommit`.
 */
export interface WholeCommit {
  oid: string;
  /** Its review units: text hunks, and binary or hunkless files. */
  total: number;
  /** The units no reviewed tag covers yet — flagged and ignored ones included. */
  unreviewed: number;
}

export type FileSystemEntryKind = "directory" | "file";

export interface FileSystemEntry {
  name: string;
  path: string;
  isSymlink: boolean;
  kind: FileSystemEntryKind;
  isRepo: boolean;
}

export interface FileSystemListing {
  path: string;
  parent: string | null;
  isRepo: boolean;
  entries: FileSystemEntry[];
}

export interface DirectoryListing {
  path: string;
  parent: string | null;
  entries: { name: string; path: string; isSymlink: boolean }[];
}

/** A test's code, or a file's tests (`C-x 4 t`). Mirrors `counterpart::Counterpart`. */
export interface Counterpart {
  /** The file asked about is a test, so `paths` is the code it tests (else its tests). */
  fromTest: boolean;
  /** Candidates, best first. */
  paths: string[];
  /** The first is strictly the best: open it without asking. */
  decisive: boolean;
}

export interface FileMatch {
  path: string;
  score: number;
  /** Char indices in `path` that matched the query. */
  indices: number[];
}

export interface TreeEntry {
  name: string;
  /** Repo-relative path. */
  path: string;
  isDir: boolean;
}

export interface TreeListing {
  path: string;
  entries: TreeEntry[];
}
