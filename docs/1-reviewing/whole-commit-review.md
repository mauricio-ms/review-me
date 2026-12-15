# Whole-commit review

> Sign off on commits you have read through in one go: `r` in the commits buffer marks
> every change of the commit (or of every selected commit) reviewed, after a `y` / `n` in
> the minibuffer that says how much it will mark.

## What happens

- **In the commits buffer**, `r` marks the commit under the cursor, or every commit of a
  `v` selection. The minibuffer asks, for example,
  `Mark all 12 changes in 3 commits reviewed? (y or n)`.
  `y` marks them in one write; `n`, `ESC` or `C-g` cancels and keeps the selection.
  `RET` does not confirm.
- **While reviewing a commit**, `r` on its own row at the top of the diff (or on the
  commit's note) does the same for that commit. `r` on a file row still reviews just that
  file. `M-x review-commit` works from anywhere: the log's cursor or selection in the log,
  the commit under review elsewhere.
- Every change of each commit is marked reviewed, as `r` on each of its files would.
  **A flagged or ignored change stays in its section**, but when the flag is later
  [resolved](resolving-flags.md), the change is reviewed rather than to review.
- A commit with nothing left to mark isn't asked about: the echo area says
  `Every change in commit abc1234 is already marked reviewed`, or
  `Commit abc1234 has no changes to review`.
- Afterwards the echo area says `Marked 3 commits reviewed`, and the commits' rows and
  the range progress update.

## How it works

1. **Count first.** `reviewWholeCommits` asks `whole_commit_plan` how many units each
   commit has (`total`) and how many no reviewed mark covers yet (`unreviewed`, flagged
   and ignored ones included). Nothing to mark means no question.
2. **Ask.** `yOrN` opens the minibuffer's `confirm` prompt. If the comparison or the log
   changed while the question was open (`isCurrent`), the answer marks nothing.
3. **Mark in one write.** `mark_commits_reviewed` runs `whole_commit::mark_reviewed` on a
   blocking worker: it plans again, then writes every commit's marks through
   `tags::add_reviewed_batch` in a single store write, all or none. Each mark is anchored
   in its own commit's scope. It returns the marks of the scope on screen.
4. **Only full oids.** `plan` rejects an abbreviation, since it would split the commit's
   review into a second scope, and one bad oid fails the whole batch.
5. **Refresh.** The returned store replaces the frontend's marks when the same comparison
   is still on screen; `refreshCommitReviews` updates the rows and the progress.
6. **In the log**, the buffer registers its handler with `setLogReviewHandler`, so
   `M-x review-commit` takes the log's cursor or selection there. The selection is held
   by oids, so paging doesn't move its ends.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Asking and marking | [`src/lib/whole-commit.ts:63`](../../src/lib/whole-commit.ts#L63) | `reviewWholeCommits` |
| `M-x review-commit` | [`src/lib/whole-commit.ts:28`](../../src/lib/whole-commit.ts#L28) | `reviewCommitHere`, `setLogReviewHandler` |
| `r` on the commit's row | [`src/components/DiffBuffer.tsx:1021`](../../src/components/DiffBuffer.tsx#L1021) | `doReview` |
| `r` in the log | [`src/components/LogBuffer.tsx:384`](../../src/components/LogBuffer.tsx#L384) | `handlers.review`, `doReview` |
| The plan and the write | [`src-tauri/src/whole_commit.rs:33`](../../src-tauri/src/whole_commit.rs#L33) | `plan`, `mark_reviewed`, `WholeCommit` |
| What is still unreviewed | [`src-tauri/src/coverage.rs:164`](../../src-tauri/src/coverage.rs#L164) | `unreviewed` |
| One write for many scopes | [`src-tauri/src/tags.rs:366`](../../src-tauri/src/tags.rs#L366) | `add_reviewed_batch`, `MarkTarget` |
| The commands | [`src-tauri/src/commands.rs:144`](../../src-tauri/src/commands.rs#L144) | `whole_commit_plan`, `mark_commits_reviewed` |

## Code

Count, ask, then mark ([`src/lib/whole-commit.ts:63`](../../src/lib/whole-commit.ts#L63)):

```ts
for (const commit of await wholeCommitPlan(repo, oids)) {
  total += commit.total;
  unreviewed += commit.unreviewed;
}
// …
if (unreviewed === 0) {
  tell(`Every change in ${what} is already marked reviewed`);
  return false;
}

const changes = total === 1 ? "the 1 change" : `all ${total} changes`;
if (!(await yOrN(`Mark ${changes} in ${what} reviewed?`))) return false;
if (!isCurrent() || busy) return false;
```

All commits or none, each in its own scope
([`src-tauri/src/whole_commit.rs:59`](../../src-tauri/src/whole_commit.rs#L59)):

```rust
pub fn mark_reviewed(repo: &Repository, root: &Path, oids: &[String]) -> AppResult<Vec<WholeCommit>> {
    let plan = plan(repo, root, oids)?;
    let batch: Vec<_> = plan
        .iter()
        .map(|c| (ReviewScope::Commit { oid: c.oid.clone() }, c.marks.clone()))
        .collect();
    tags::add_reviewed_batch(root, &batch)?;
    Ok(plan)
}
```

## Decisions

- **Say how much before marking.** A whole commit can be dozens of changes; the question
  names the number so `y` is an informed answer.
- **Mark under flags too.** Every unit gets a reviewed mark, flagged ones included, so
  resolving a flag later leaves the unit reviewed instead of sending it back to
  To review. The flag still wins while it is open.
- **One write.** A selection of commits is marked in a single store write, so a failure
  never leaves half of them marked.
- **Not on a key in the diff's file rows.** `r` on a file row reviews the file; only the
  commit's own rows stand for the whole commit.

## Tests

- `src-tauri/src/whole_commit.rs`: `marks_every_unit_on_its_own_side_and_says_how_many`,
  `skips_reviewed_units_marks_flagged_ones_and_keeps_flags_and_ignores`,
  `marks_only_the_named_commit_scopes`, `a_root_commit_reviews_as_all_added`,
  `a_bad_oid_fails_the_whole_batch_without_writing`,
  `a_commit_with_no_changes_has_nothing_to_mark`.
- `tests/whole-commit.tsx` (`npm run test:whole-commit`): `r` in the log asks how much it
  marks; a selection is one batch; a commit with nothing left isn't asked about; failures
  keep the selection; `r` on the commit's row marks the commit and on a file row just the
  file; answers and writes that land after the comparison changed mark nothing.

## To change

- **The question's wording:** `reviewWholeCommits` in `lib/whole-commit.ts`.
- **What counts as a unit:** `unreviewed` and `summarize` in `coverage.rs` (kept in step
  with `coverage.ts`).

## See also

- [The commits buffer](commits-buffer.md): where `r` and the selection live.
- [Marks](marks.md): what a reviewed mark is.
- [Resolving flags](resolving-flags.md): `x`, the other batch action in the log.
