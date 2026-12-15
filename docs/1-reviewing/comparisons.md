# Comparisons

> The diff buffer always shows one of three things: the uncommitted changes, a branch
> against its base, or a single commit. Whichever it is, the app says which, and the
> marks you make belong to it alone. The two committed-history modes never touch the
> checkout.

## What happens

| Comparison | What it shows | How to get there |
| --- | --- | --- |
| **Working tree** (the default) | everything uncommitted against `HEAD`, staged or not, untracked files included | `C-x v =` (`M-x worktree`) |
| **Branches** | `git diff base...branch`: the review branch's work since it forked from the base | `M-x compare`, or `b` in the commits buffer |
| **Commit** | `git show <commit>`: one commit against its first parent | `RET` in the commits buffer (`C-x g`), or `M-x show` |

- The diff buffer's header and the mode line always name the comparison: the branch in
  worktree mode, `master...feature` for a branch pair, `abc1234 subject` for a commit.
- **Opening a repository always starts on the working tree.** When it is clean, the app
  lands on the [commits buffer](commits-buffer.md) instead, because the diff would be empty.
- **Committed history is read-only.** A branch or commit comparison never fetches, checks
  out, stages or writes anything. Only refs and objects the clone already has are offered,
  and a dirty checkout can't change what you see. Since both sides are already
  committed, [committing reviewed changes](committing-reviewed-changes.md) is disabled.
- **Merges are reviewed against their first parent**, never as a combined diff. A root
  commit has no parent, so all of it reads as additions.
- A commit's diff starts with its message, as magit's revision buffer does: subject,
  author and date, then the body. `TAB` on it folds it to the subject line, and it stays
  folded for the next commit until you unfold it.
- `C-x x g` (`M-x refresh`) recomputes the comparison on screen. A branch pair picks up
  new commits on either side. A commit can't change, so only its marks are re-read.
- `q` in the diff, while reviewing a commit or a range, goes back to the commits buffer
  on the same row and puts the diff back on the working tree.
- Each comparison has its own marks: reviewing a hunk in `master...feature` says nothing
  about the same lines in the working tree, another branch pair, or the commit that
  introduced them (see [anchoring](anchoring.md)).

## How it works

1. **A spec names the comparison.** `DiffSpec` is `{kind: "worktree"}`,
   `{kind: "branches", baseRef, targetRef, strategy: "mergeBase"}` or
   `{kind: "commit", oid, branchRef}`. Two invariants hold everywhere: refs are
   **canonical** (`refs/heads/x`, `refs/remotes/origin/x`), so a local `x` and
   `origin/x` are never confused, and commit oids are **the full 40 characters**, so an
   abbreviation can't split one commit's review in two. A typed revision is resolved with
   `resolve_commit` before a spec is built.
2. **One loading path.** Every switch goes through `applyComparison(spec)`. It computes
   the diff (`compute_diff`) and loads that comparison's marks (`load_tags` with
   `scopeForSpec(spec)`), and only when both succeed does it commit them to the stores
   together. A failure leaves the previous comparison on screen with the error in the
   diff status. Each call takes a ticket, so an older request that finishes late is
   dropped.
3. **The backend diffs trees.** `diff::compute` dispatches by kind:
   - worktree: `HEAD`'s tree against the working directory through the index, with
     untracked files, skipping review-me's own `.review-me/` folder;
   - branches: `branches::resolve` finds both tips and their merge base, then diffs the
     merge-base tree against the target tree;
   - commit: `commits::resolve` finds the commit and its first parent (none for a root
     commit), then diffs the two trees.
   All three detect renames and use 3 lines of context.
4. **Binary detection differs by mode.** The worktree diff probes `HEAD`'s blob and the
   file on disk (`path_change_is_binary`); both committed modes probe the delta's own
   blobs (`delta_change_is_binary`), because the revision under review usually isn't
   checked out. Both look for a NUL byte; libgit2's own flag is unreliable before patches
   are generated.
5. **Everything follows the comparison.** After applying, `applyComparison` points the
   [project buffer](../2-project/README.md) at the comparison's revision
   (`ambientSource`: the checkout, the target branch's tip, or the commit), re-reads,
   re-points or closes open files (`reconcileFileBuffers`), clears the
   [jump history](../3-navigation/jump-history.md) when the comparison or its revision
   changed, and warms the [cross-reference](../3-navigation/cross-references.md) index
   in the background.
6. **Identity decides resets.** `sameSpec` compares two specs: a branch pair by its refs,
   a commit by its oid alone. When the identity changes, `comparisonEpoch` goes up, which
   resets folds and the diff cursor. A refresh of the same comparison keeps them.

| Revision | Worktree | Branches | Commit |
| --- | --- | --- | --- |
| New side (`ambientSource`) | the working tree | the target's tip | the commit |
| Old side (`baseSource`) | `HEAD` | the merge base | the first parent (none for a root commit) |
| Review scope (`scopeForSpec`) | `worktree` | `{branches, baseRef, targetRef}` | `{commit, oid}` |

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The spec and its metadata | [`src/types/diff.ts:18`](../../src/types/diff.ts#L18) | `DiffSpec`, `Comparison`, `sameSpec`, `comparisonLabel`, `readsCommittedHistory` |
| Loading a comparison | [`src/lib/open-repo.ts:34`](../../src/lib/open-repo.ts#L34) | `applyComparison`, `refreshDiff` |
| Entering and leaving history | [`src/lib/open-repo.ts:120`](../../src/lib/open-repo.ts#L120) | `enterCommit`, `enterLogRange`, `leaveHistory` |
| The applied spec | [`src/state/repo.ts:102`](../../src/state/repo.ts#L102) | `useRepoStore.applyComparison`, `comparisonEpoch` |
| Review scope of a spec | [`src/types/tags.ts:21`](../../src/types/tags.ts#L21) | `scopeForSpec` |
| New and old revisions | [`src/lib/project.ts:52`](../../src/lib/project.ts#L52) | `ambientSource`, `baseSource` |
| Computing the diff | [`src-tauri/src/diff.rs:164`](../../src-tauri/src/diff.rs#L164) | `compute`, `compute_worktree`, `compute_branches`, `compute_commit` |
| Binary detection | [`src-tauri/src/diff.rs:483`](../../src-tauri/src/diff.rs#L483) | `path_change_is_binary`, `delta_change_is_binary` |
| Branch pair → merge base | [`src-tauri/src/branches.rs:171`](../../src-tauri/src/branches.rs#L171) | `resolve` |
| Revision → commit and parent | [`src-tauri/src/commits.rs:241`](../../src-tauri/src/commits.rs#L241) | `resolve` |

## Code

The single loading path. Both loads must succeed, and only the newest request may write
([`src/lib/open-repo.ts:34`](../../src/lib/open-repo.ts#L34)):

```ts
export async function applyComparison(spec: DiffSpec): Promise<void> {
  const repoStore = useRepoStore.getState();
  const path = repoStore.repoPath;
  if (!path) return;
  const ticket = ++requestSeq;
  const epoch = repoStore.comparisonEpoch;
  const isCurrent = () => {
    const now = useRepoStore.getState();
    return ticket === requestSeq && now.repoPath === path && now.comparisonEpoch === epoch;
  };
  repoStore.setStatus({ kind: "loading" });
  try {
    const diff = await computeDiff(path, spec);
    if (!isCurrent()) return;
    const tags = await loadTags(path, scopeForSpec(spec));
    if (!isCurrent()) return; // a newer selection or repository already won
    // …
    useRepoStore.getState().applyComparison(spec, diff);
    useTagsStore.getState().setStore(tags);
    // …
```

The backend dispatch ([`src-tauri/src/diff.rs:164`](../../src-tauri/src/diff.rs#L164)):

```rust
/// Compute the diff `spec` asks for. Never mutates the repository.
pub fn compute(repo: &Repository, spec: &DiffSpec) -> AppResult<DiffSummary> {
    match spec {
        DiffSpec::Worktree => compute_worktree(repo),
        DiffSpec::Branches {
            base_ref,
            target_ref,
            strategy: DiffStrategy::MergeBase,
        } => compute_branches(repo, &branches::resolve(repo, base_ref, target_ref)?),
        DiffSpec::Commit { oid, branch_ref } => {
            compute_commit(repo, &commits::resolve(repo, oid)?, branch_ref.as_deref())
        }
    }
}
```

A commit's identity is its oid; the branch it was picked from is display only
([`src/types/diff.ts:162`](../../src/types/diff.ts#L162)):

```ts
export function sameSpec(a: DiffSpec, b: DiffSpec): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "worktree" || b.kind === "worktree") return true;
  if (a.kind === "branches" || b.kind === "branches") {
    return (
      a.kind === "branches" &&
      b.kind === "branches" &&
      a.baseRef === b.baseRef &&
      a.targetRef === b.targetRef &&
      a.strategy === b.strategy
    );
  }
  // A commit is identified by its oid alone; `branchRef` is display context, so
  // re-picking the same commit from another branch is not a new comparison.
  return a.oid === b.oid;
}
```

## Decisions

- **Merge base, not two dots.** A branch comparison is always `base...target`: what the
  branch did since it forked, not how it differs from wherever the base has gone since.
  There is no direct two-dot mode.
- **First parent, never combined.** A merge is reviewed against parent 1, so what it
  brought in from the other side reads as the merge's own work. A combined diff was not
  built.
- **Never touch the checkout.** Committed history is read from trees, so a branch that
  isn't checked out reviews like any other, and nothing fetches: remote-tracking branches
  are as fresh as your last `git fetch`.
- **Canonical refs and full oids everywhere.** A shorthand `x` could mean `refs/heads/x`
  or a remote's `x`, and an abbreviated oid could name one commit two ways. Either would
  split a review's marks.
- **The branch a commit came from is display only.** It is left out of `sameSpec` and of
  the review scope, so the same commit reached from two branches is one review.
- **All or nothing.** A comparison and its marks are applied together, so the screen never
  shows one comparison's diff with another's marks.

## Tests

- `src-tauri/src/diff.rs`: `detects_modified_added_and_untracked`,
  `leaves_review_me_state_out_of_the_worktree_diff`, `marks_staged_files`,
  `branch_diff_uses_merge_base_and_reports_every_status`,
  `branch_diff_ignores_a_dirty_worktree_and_index`,
  `branch_diff_follows_a_moved_branch_on_recompute`,
  `commit_diff_uses_the_first_parent_of_a_merge`, `root_commit_reads_as_all_additions`,
  `commit_spec_and_comparison_match_the_typescript_shape`,
  `comparison_never_mutates_the_repository`.
- `src-tauri/src/branches.rs`: `resolve_finds_merge_base_and_rejects_same_ref`,
  `resolve_uses_the_true_merge_base_when_both_sides_moved`.
- `tests/loading.ts` (`npm run test:loading`): comparison and tags applied together; a
  failed tag load keeps the previous comparison; older responses and failures can't
  replace a newer selection; changing repositories invalidates pending requests; refresh
  keeps folds and history; a moved branch re-points open buffers.

## To change

- **A new comparison mode:** a `DiffSpec` variant needs a matching `Comparison` variant,
  a `ReviewScope` variant, a `Snapshot` arm in `tags.rs`, cases in `sameSpec`,
  `comparisonLabel` and `scopeForSpec`, and cases in `ambientSource` and `baseSource` so
  the project buffer follows it. If it involves a branch, take it from the
  [branch under review](branch-under-review.md).
- **Context lines:** `context_lines(3)` in each `compute_*` function of `diff.rs`.
- **What counts as "not the worktree":** use `readsCommittedHistory(spec)` rather than
  checking for `branches`.

## See also

- [The branch under review](branch-under-review.md): where a branch comparison's target
  and base come from.
- [The commits buffer](commits-buffer.md): the way into commit review.
- [Anchoring](anchoring.md): how marks are scoped to a comparison.
