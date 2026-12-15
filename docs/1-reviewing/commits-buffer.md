# The commits buffer

> `C-x g` lists the commits the branch under review introduced, the way magit's status
> does, with each commit's review progress beside it. It is the way into reviewing one
> commit at a time: `RET` opens a commit, `q` comes back to the same row.

## What happens

- **The header** has a `Head:` line, `Review:` when the branch under review isn't the
  checkout, `Base:` (or `Upstream:`) naming what the branch is held against, and
  `Changes:` when the working tree is dirty.
- **The list's title says what it lists:**

  | Title | Lists | When |
  | --- | --- | --- |
  | **Unmerged into master** | `base..branch`, also hiding the base's upstream | the branch is held against a base |
  | **Unpushed to origin/feature** | `upstream..branch`: what an agent just committed | the branch is held against what it tracks, or is its own base with something unpushed |
  | **Recent commits** | the whole history | there is no base, or the branch is its own base with nothing unpushed |

  An empty list is a real answer: "no commits beyond master", or everything is pushed.
  Commits on the base's upstream are left out too, so a stale local `master` can't leak
  mainline work in.
- **Each row** shows the short oid, the ref decorations (local branches, then
  remote-tracking, then tags; the branch under review boxed), the subject, the author and
  the age. Then its review: `✓` when every change is reviewed or ignored and none is
  flagged, `done/total` while partial, `⚑ n` flags and `✎ n` notes.
- **Review progress**, pinned above the list, shows the percentage of changes complete
  across the **entire** listed range, commits not yet loaded included. Each text hunk or
  binary file counts as one change, so bigger commits weigh more. Reviewed and ignored
  changes are complete; flagged ones stay pending. It reads, for example,
  `62% 31/50 changes complete · 2 flagged · 4 ignored`, never rounds up to 100% while a
  change is left, and says `calculating…`, `progress unavailable` or
  `no changes to review` when it should.
- History pages in as the cursor or the scrollbar nears the end. The buffer reloads every
  time it is shown, on `C-x x g`, and when the branch under review or its base changes;
  the cursor stays on the same commit across reloads.
- While a commit is open in another window, marking it updates its row and the progress
  at once.
- **`M-x show`** keeps a picker for what the list can't do: filter the branch's whole
  history (its newest 300 commits) by subject or author, or resolve a typed sha against
  the whole object database, a commit on another branch entirely included.
- A repository that is clean on open lands here rather than on an empty diff.

| Key | Action |
| --- | --- |
| `j` / `k` | Next / previous commit |
| `g g` / `G` | Newest / oldest loaded commit |
| `RET` | Review this commit against its first parent, in the diff buffer |
| `o` | The same, in the other window (the log stays beside it) |
| `b` | Review the whole listed range as one `base...branch` diff |
| `v` / `V` | Select commits; motions extend the selection |
| `r` | Mark this commit, or the selected ones, [reviewed as a whole](whole-commit-review.md) |
| `x` | [Resolve the flags](resolving-flags.md) on this commit or the selected ones |
| `u` | [Unmark](marks.md): every mark off this commit or the selected ones (asks first) |
| `C-s` | Find a commit by subject (see [search](../3-navigation/search.md)) |
| `n` / `N` | Repeat the log's own commit search |
| `ESC` / `C-g` | Cancel the selection |
| `q` (in the diff) | Back here, on the same row |

## How it works

1. **What is listed.** The log lists `logRef()` (the
   [branch under review](branch-under-review.md), else `HEAD`) against `logBase()` (its
   base). `commits::resolve_range` turns them into a `LogRange` plus a tip and the commits
   to hide:
   - the base is the branch's upstream → `Unpushed`, hiding the upstream;
   - the base resolves → `Unmerged`, hiding the base and the base's own upstream;
   - otherwise, if the branch is ahead of its upstream → `Unpushed`, else `All`.
   `M-x export` uses the same function, so the export covers exactly the log's commits.
2. **Pages.** `loadLog` asks `list_commits` for the first 200 commits (`PAGE`);
   `loadMoreLog` asks for the next ones with `skip`, dropping any commit already listed in
   case the branch moved between pages. The revwalk is time-ordered and topological, so
   commits made in the same second still list children before parents.
3. **Row progress.** `commit_reviews` computes a diff only for the commits that have a
   mark in their scope (`tags::marked_scopes`), and summarises it with
   `coverage::summarize`. Untouched commits have no badge to compute.
4. **Range progress.** `log_coverage` walks the whole range, computes every commit's diff,
   loads the marks of those that have any, and sums the units. It runs on a blocking
   worker, so a large history leaves the log usable. A diff failure fails the summary
   rather than dropping work from the denominator.
5. **Stale replies.** `useLogStore.epoch` goes up on every reload, range change and reset;
   a page or review reply from an older epoch is dropped. The range progress has its own
   ticket (`coverageSeq`), so paging can't cancel it.
6. **Entering and leaving.** `RET` calls `enterCommit` (a `{kind: "commit"}` comparison,
   then the diff buffer); `b` calls `enterLogRange`. `q` in the diff calls `leaveHistory`:
   back to the log, the left commit's row refreshed, and the diff put back on the working
   tree. The buffer stays mounted and tracks its cursor by oid, so you come back to the
   same row.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The buffer | [`src/components/LogBuffer.tsx:142`](../../src/components/LogBuffer.tsx#L142) | `LogBuffer`, `rangeTitle`, `RefLabel` |
| Row badges | [`src/components/LogBuffer.tsx:38`](../../src/components/LogBuffer.tsx#L38) | `ReviewBadges` |
| Range progress | [`src/components/LogBuffer.tsx:73`](../../src/components/LogBuffer.tsx#L73) | `ReviewProgress` |
| Key handlers | [`src/components/LogBuffer.tsx:382`](../../src/components/LogBuffer.tsx#L382) | `handlers` |
| Loading and paging | [`src/lib/log.ts:34`](../../src/lib/log.ts#L34) | `loadLog`, `loadMoreLog`, `refreshCommitReviews`, `refreshLogCoverage`, `PAGE` |
| Listed ref and base | [`src/lib/log.ts:20`](../../src/lib/log.ts#L20) | `logRef`, `logBase` |
| Log state | [`src/state/log.ts:55`](../../src/state/log.ts#L55) | `useLogStore`, `epoch` |
| Entering and leaving | [`src/lib/open-repo.ts:120`](../../src/lib/open-repo.ts#L120) | `enterCommit`, `enterLogRange`, `leaveHistory` |
| The range | [`src-tauri/src/commits.rs:69`](../../src-tauri/src/commits.rs#L69) | `LogRange`, `resolve_range` |
| A page | [`src-tauri/src/commits.rs:160`](../../src-tauri/src/commits.rs#L160) | `list`, `decorations`, `CommitInfo` |
| Progress | [`src-tauri/src/coverage.rs:42`](../../src-tauri/src/coverage.rs#L42) | `commit_reviews`, `log_coverage`, `summarize` |
| `M-x show` | [`src/components/CommitPickHost.tsx`](../../src/components/CommitPickHost.tsx) | `CommitPickHost`, `HISTORY_LIMIT` |

## Code

Choosing the range ([`src-tauri/src/commits.rs:107`](../../src-tauri/src/commits.rs#L107)):

```rust
let tip = resolve(repo, ref_name)?.oid;
let upstream = branches::upstream(repo, ref_name);
if let Some(base_ref) = base_ref.filter(|base| *base != ref_name) {
    if let Some(upstream) = upstream.as_ref().filter(|upstream| upstream.ref_name == base_ref) {
        return Ok(unpushed(tip, upstream));
    }
    if let Ok(base) = find_commit(repo, base_ref) {
        let mut hide = vec![base.id()];
        hide.extend(branches::upstream(repo, base_ref).map(|upstream| upstream.oid));
        return Ok(ResolvedRange {
            tip,
            hide,
            range: LogRange::Unmerged {
                base_ref: base_ref.to_string(),
                base_name: shorthand(base_ref).to_string(),
            },
        });
    }
}
if let Some(upstream) = &upstream {
    let (ahead, _) = repo.graph_ahead_behind(tip, upstream.oid)?;
    if ahead > 0 {
        return Ok(unpushed(tip, upstream));
    }
}
```

Progress sums units over the whole range, not commit percentages
([`src-tauri/src/coverage.rs:75`](../../src-tauri/src/coverage.rs#L75)):

```rust
for oid in walk {
    let oid = oid?.to_string();
    let summary = diff::compute(
        repo,
        &DiffSpec::Commit {
            oid: oid.clone(),
            branch_ref: None,
        },
    )?;
    let scope = ReviewScope::Commit { oid };
    let store = if marked.contains(&scope) {
        tags::load(root, &scope)?
    } else {
        TagStore::default()
    };
    let coverage = summarize(&summary.files, &store);
    out.total += coverage.total;
    out.reviewed += coverage.reviewed;
    out.flagged += coverage.flagged;
    out.ignored += coverage.ignored;
}
```

Never showing 100% too early ([`src/components/LogBuffer.tsx:73`](../../src/components/LogBuffer.tsx#L73)):

```ts
const done = coverage ? coverage.reviewed + coverage.ignored : 0;
// Never display 100% while even one change remains unfinished.
const percent = coverage?.total ? Math.floor((done * 100) / coverage.total) : 0;
```

## Decisions

- **What the branch introduced, not everything reachable.** A review is about the
  branch's own work; mainline history is noise.
- **Upstream as the first base.** An agent commits on a branch that tracks a remote one,
  so "what isn't pushed yet" is usually exactly what needs review.
- **Hide the base's upstream too.** A local `master` that is behind `origin/master` would
  otherwise list mainline commits as the branch's own.
- **An empty range is an answer.** "No commits beyond master" is not a reason to fall back
  to the whole history.
- **Weight by changes.** A one-line commit and a 40-hunk commit don't count the same in
  the progress.
- **Reload on show.** An agent may commit in the background, so the log is never a stale
  snapshot; tracking the cursor by oid keeps you on your row.

## Tests

- `src-tauri/src/commits.rs`: `lists_only_the_commits_a_branch_introduced_over_its_base`,
  `a_branch_level_with_its_base_introduced_nothing`, `hides_the_bases_upstream_too`,
  `the_base_itself_lists_what_is_unpushed`,
  `held_against_its_upstream_a_branch_lists_what_it_hasnt_pushed`,
  `pages_through_history_with_skip`, `decorates_commits_with_the_refs_pointing_at_them`,
  `resolves_abbreviations_and_reports_the_first_parent`.
- `src-tauri/src/coverage.rs`: `untouched_commit_has_every_unit_left_to_review`,
  `commit_reviews_cover_only_marked_commits`.
- `tests/log.tsx` (`npm run test:log`): progress covers the full range and doesn't change
  as pages load; switching the base invalidates old replies; late failures can't replace
  newer progress; change-weighted completion; empty ranges; never rounds up to 100%;
  reviewing a commit refreshes a visible log.

## To change

- **Page size:** `PAGE` in `lib/log.ts`; when to page in: `PREFETCH_ROWS` and
  `PREFETCH_PX` in `LogBuffer.tsx`.
- **What a range lists:** `resolve_range` in `commits.rs` (and `M-x export` follows).
- **`M-x show`'s depth:** `HISTORY_LIMIT` in `CommitPickHost.tsx`.

## See also

- [Comparisons](comparisons.md): the commit and range comparisons this enters.
- [Whole-commit review](whole-commit-review.md) and
  [resolving flags](resolving-flags.md): `r` and `x` here.
- [Notes](notes.md): `M-x export` lists the same commits.
