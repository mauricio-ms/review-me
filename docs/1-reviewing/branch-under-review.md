# The branch under review

> review-me keeps its own "checkout": the branch you are reviewing. You name it once, with
> `M-x checkout`, and both the branch comparison and the commits buffer follow it. It is
> app-level only: nothing is fetched, checked out or written.

## What happens

- The mode line shows the branch as `review: <branch>`. It starts as whatever the working
  tree is on, else the repository's default branch (when `HEAD` is detached). A
  repository with no branches has none: `M-x compare` is disabled and the commits buffer
  lists `HEAD`.
- **When it differs from the checkout, the segment turns amber**, a reminder that the
  working-tree diff still belongs to the real checkout. Its tooltip says
  `reviewing refs/heads/feature — the working tree is on master`.
- **`M-x checkout`** (**Branch to review**) lists every local and remote-tracking branch,
  badged `reviewing`, `default`, `checkout`, `local` or `remote`, with the short oid.
  Selection starts on the branch already under review. `origin/HEAD` is never listed:
  it is an alias for a branch that is.
- **`M-x compare`** (**Compare against**) asks only for a **base** and shows
  `base...branch`. It starts on the current base. The branch under review is dimmed and
  can't be picked, since it can't be its own base. An unknown ref or two branches with no
  common ancestor show as an error under the list, and the picker stays open.
- **The base.** Until `M-x compare` picks one, a branch is held against the branch it
  tracks (its upstream), so the commits buffer lists what isn't pushed yet; a branch that
  tracks nothing is held against the default branch. Once picked, the base stays for the
  session, across `M-x checkout` too.
- **The default branch** is what `refs/remotes/*/HEAD` points at (`origin` first,
  preferring the local branch of the same name), else `master`, else `main`.
- **Switching while comparing branches re-targets the comparison**, so you can walk
  several branches against one base. If the new branch *is* that base, there is nothing to
  compare, and the diff drops back to the working tree. A commit comparison is left
  alone: a commit belongs to no branch in particular.
- Neither picker fetches, so remote-tracking branches are as fresh as your last
  `git fetch`.

## How it works

1. **Seeded on open.** `repo::info` picks `review_branch_ref`: `HEAD`'s branch, else
   `default_branch_ref`. It also picks `review_base_ref` with `branches::review_base_ref`:
   the branch's upstream, else the default branch. `openRepoByPath` stores both in
   `useRepoStore` as `reviewBranch` and `reviewBase`.
2. **Checkout.** `CheckoutBranchHost` lists `list_branches` and calls
   `switchReviewBranch`. Unless a base was chosen (`reviewBaseChosen`), the new branch's
   own base comes along, asked of the backend with `review_base`. The commits buffer
   reloads if it was ever opened. An active branch comparison is re-applied with the new
   target, or falls back to `WORKTREE_SPEC` when target and base would be the same ref.
3. **Compare.** `BranchCompareHost` builds `{kind: "branches", baseRef: row.name,
   targetRef: reviewBranch.ref}` and applies it. Only when that succeeds does
   `chooseReviewBase` store the base with `reviewBaseChosen = true` and reload the log, so
   the log and the branch diff always share one base.
4. **The listing.** `branches::list` returns locals then remotes, each sorted by name,
   skipping symbolic refs. `name` is the canonical ref; `display` is the shorthand shown.

| State | Set by | Used by |
| --- | --- | --- |
| `reviewBranch` | open, `M-x checkout` | `M-x compare` (target), the commits buffer (listed ref), `M-x export` |
| `reviewBase` | open, `M-x checkout` (unless chosen), `M-x compare` | the commits buffer (its base), `b` in the log, the compare picker's default |
| `reviewBaseChosen` | `M-x compare` | whether `M-x checkout` replaces the base |

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The branch and base | [`src/state/repo.ts:27`](../../src/state/repo.ts#L27) | `reviewBranch`, `reviewBase`, `reviewBaseChosen` |
| Seeding on open | [`src-tauri/src/repo.rs:80`](../../src-tauri/src/repo.rs#L80) | `info` |
| Upstream, then default branch | [`src-tauri/src/branches.rs:161`](../../src-tauri/src/branches.rs#L161) | `review_base_ref`, `upstream` |
| The default branch | [`src-tauri/src/branches.rs:96`](../../src-tauri/src/branches.rs#L96) | `default_branch_ref`, `DEFAULT_CANDIDATES` |
| Listing branches | [`src-tauri/src/branches.rs:51`](../../src-tauri/src/branches.rs#L51) | `list`, `BranchInfo` |
| Switching branch | [`src/lib/open-repo.ts:183`](../../src/lib/open-repo.ts#L183) | `switchReviewBranch` |
| Choosing the base | [`src/lib/open-repo.ts:169`](../../src/lib/open-repo.ts#L169) | `chooseReviewBase` |
| `M-x checkout` picker | [`src/components/CheckoutBranchHost.tsx:23`](../../src/components/CheckoutBranchHost.tsx#L23) | `CheckoutBranchHost` |
| `M-x compare` picker | [`src/components/BranchCompareHost.tsx:24`](../../src/components/BranchCompareHost.tsx#L24) | `BranchCompareHost` |
| The mode-line segment | [`src/components/BufferStatusBar.tsx:105`](../../src/components/BufferStatusBar.tsx#L105) | `status-review-branch`, `is-elsewhere` |

## Code

Switching the branch under review: the base follows unless it was chosen, and an active
branch comparison is re-targeted ([`src/lib/open-repo.ts:183`](../../src/lib/open-repo.ts#L183)):

```ts
export async function switchReviewBranch(branch: ReviewBranch): Promise<void> {
  const { repoPath, reviewBranch, reviewBase, reviewBaseChosen, comparison } =
    useRepoStore.getState();
  if (!repoPath || reviewBranch?.ref === branch.ref) return;
  const base = reviewBaseChosen
    ? reviewBase
    : asReviewBranch(await reviewBaseFor(repoPath, branch.ref));
  useRepoStore.getState().setReviewBranch(branch);
  useRepoStore.getState().setReviewBase(base, reviewBaseChosen);
  // The log lists the review branch, so it follows too — once it has been opened.
  if (useLogStore.getState().ref !== null) void loadLog();
  if (comparison.kind !== "branches") return;
  // Held against the old branch's base, the comparison moves to the new one's.
  const baseRef =
    base && comparison.baseRef === reviewBase?.ref ? base.ref : comparison.baseRef;
  const spec: DiffSpec =
    baseRef === branch.ref
      ? WORKTREE_SPEC
      : { ...comparison, baseRef, targetRef: branch.ref };
  await applyComparison(spec);
}
```

The base a branch starts with ([`src-tauri/src/branches.rs:161`](../../src-tauri/src/branches.rs#L161)):

```rust
pub fn review_base_ref(repo: &Repository, branch_ref: Option<&str>) -> Option<String> {
    branch_ref
        .and_then(|branch| upstream(repo, branch))
        .map(|upstream| upstream.ref_name)
        .or_else(|| default_branch_ref(repo))
}
```

The compare picker stores the base only after the comparison applied
([`src/components/BranchCompareHost.tsx:91`](../../src/components/BranchCompareHost.tsx#L91)):

```ts
const activate = useCallback(
  async (row: BranchInfo) => {
    if (!reviewBranch || applying) return;
    const spec: DiffSpec = {
      kind: "branches",
      baseRef: row.name,
      targetRef: reviewBranch.ref,
      strategy: "mergeBase",
    };
    setApplying(true);
    setError(null);
    try {
      await applyComparison(spec);
      // The log lists what the branch introduced over this same base from now on.
      chooseReviewBase({ ref: row.name, display: row.display });
      close();
    } catch (e) {
      // Stay open so the reviewer can pick a different base.
      setError(errorMessage(e));
    // …
```

## Decisions

- **One place to choose a branch.** Before it existed, the compare and commit pickers each
  asked for a branch. Now the target is always the branch under review and the commits
  buffer lists the same branch, so a branch is named once. A new feature that needs a
  branch takes `reviewBranch` rather than adding a picker.
- **App-level only.** Switching never checks anything out, so reviewing a branch you
  don't have checked out works like any other, and the working tree you may be editing is
  never disturbed. The amber segment exists because the working-tree diff still follows
  the real checkout.
- **Upstream before default branch.** An agent usually commits on a branch that tracks a
  remote one: held against its upstream, the log shows exactly what it hasn't pushed.
- **Prefer the local default branch.** When `origin/HEAD` points at `origin/master` and a
  local `master` exists, the local one is used: it's what a reviewer means, and it can be
  compared offline.

## Tests

- `src-tauri/src/repo.rs`: `review_branch_starts_on_the_checked_out_branch`,
  `detached_head_falls_back_to_the_default_branch`,
  `a_repo_with_no_commits_has_no_review_branch`.
- `src-tauri/src/branches.rs`: `lists_local_branches_with_current_and_default`,
  `lists_remote_branches_after_locals_and_skips_head_alias`,
  `review_base_is_the_branchs_upstream_else_the_default_branch`.
- `tests/log.tsx`: switching the base invalidates old aggregate and page replies; late
  failures can't replace progress from a newer branch.

## To change

- **Default branch candidates:** `DEFAULT_CANDIDATES` in `branches.rs`.
- **Badges in the pickers:** `renderRow` in `CheckoutBranchHost.tsx` and
  `BranchCompareHost.tsx`.
- **What a branch is held against:** `review_base_ref` in `branches.rs` (on open and on
  checkout) and `chooseReviewBase` in `open-repo.ts` (after a compare).

## See also

- [Comparisons](comparisons.md): the branch pair this feeds.
- [The commits buffer](commits-buffer.md): lists what the branch introduced over its base.
