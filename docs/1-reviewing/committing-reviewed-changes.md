# Committing reviewed changes

> In the working-tree diff, `C-x v v` stages exactly the hunks and files you marked
> reviewed, and commits them with a message you write in a Vim editor, magit-style.
> Everything else stays uncommitted in the working tree, and the reviewed marks of what
> was committed are cleared.

## What happens

- **`C-x v v`** (`M-x commit`) opens the commit dialog. It is disabled while reviewing a
  branch pair or a single commit: both sides are already committed.
- **Already-staged work is never mixed in silently.** If the index already has staged
  changes, the dialog lists them and asks whether to unstage them first
  (`y` / `RET` unstage and continue, `n` / `C-g` cancel).
- Then the reviewed content is staged and the message editor opens with a template:

  ```
  # Please enter the commit message for your reviewed changes.
  # Lines starting with '#' will be ignored.
  # :wq or :x commits. :q or :cq aborts and unstages.
  #
  # Reviewed units staged: 4
  # Changes to be committed:
  ```

- `C-c C-c` (or `:wq` / `:x`) commits; `C-c C-k` (or `:q` / `:cq`) aborts and unstages
  what was staged.
- **Only fully reviewed, unflagged, unignored units are staged.** A hunk needs a reviewed
  mark covering it and no flag or ignore touching it; a binary or hunkless file needs a
  reviewed file mark. Pure deletions, deleted files, binary changes, untracked files and
  renames are all handled. Reviewed changes that couldn't be staged are counted in the
  template.
- After committing, the reviewed marks of the committed units are removed from the
  working-tree review (the code is in `HEAD` now); other marks stay. Edits made in the
  working tree after staging are not picked up and stay uncommitted.
- If the commit was created but clearing its marks failed, the error names the commit:
  fix the storage problem and retry, and only the cleanup runs, never a second commit.
  Reopening the dialog after a restart finishes it too.

## How it works

1. **Preflight.** `reviewed_commit_preflight` finishes any pending cleanup from an earlier
   commit, then reports what is staged and how many reviewed units are eligible.
2. **Eligibility.** `reviewed_hunks` loads the **worktree** marks only, diffs the working
   tree with the index, and sorts every hunk and file into eligible or excluded using
   `coverage.rs`'s `covers`, `overlaps`, `covers_file` and `names_file`.
3. **Prepare.** `prepare_reviewed_commit` unstages existing staging when confirmed, applies
   the eligible hunks to the index (`stage_hunks`, through libgit2's apply), adds or
   removes the eligible files (`stage_files`), and records a `Preparation`: `HEAD`, its
   branch, the staged index tree and the reviewed tag ids. It is saved in the worktree's
   git directory as `review-me-prepared.json`, so a restart can't lose it.
4. **Rollback.** If anything fails while preparing, the index is restored, but only if it
   is still the state this preparation last wrote: another process's newer staging is
   never replaced, and an `index.lock` is never removed.
5. **Commit.** `commit_reviewed_changes` cleans the message (dropping `#` lines), checks
   that the tag selection, `HEAD`, its branch and the index tree are all as prepared, and
   refuses an empty message or an empty tree. It writes the commit object first and
   records its oid in the preparation, then moves the branch to it.
6. **Cleanup.** `finish_cleanup` removes the committed reviewed tags
   (`tags::remove_reviewed_by_ids`, worktree scope only) and the preparation file. Because
   the commit oid was recorded before `HEAD` moved, a retry recognises the commit and only
   cleans up.
7. **Abort** unstages the prepared content, unless the index or `HEAD` changed since
   preparation, in which case it refuses rather than discarding someone else's work.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The dialog | [`src/components/CommitReviewedHost.tsx:64`](../../src/components/CommitReviewedHost.tsx#L64) | `CommitReviewedHost`, `commitTemplate`, `Phase` |
| Frontend calls | [`src/lib/review-commit.ts`](../../src/lib/review-commit.ts) | `preflightReviewedCommit`, `stageReviewedCommit`, `cancelReviewedCommit`, `finishReviewedCommit` |
| Preflight, prepare, abort, commit | [`src-tauri/src/review_commit.rs:189`](../../src-tauri/src/review_commit.rs#L189) | `preflight`, `prepare`, `prepare_with`, `abort`, `commit` |
| The preparation record | [`src-tauri/src/review_commit.rs:47`](../../src-tauri/src/review_commit.rs#L47) | `Preparation`, `preparation_path`, `verify_preparation` |
| Eligibility | [`src-tauri/src/review_commit.rs:419`](../../src-tauri/src/review_commit.rs#L419) | `reviewed_hunks` |
| Staging | [`src-tauri/src/review_commit.rs:561`](../../src-tauri/src/review_commit.rs#L561) | `stage_hunks`, `stage_files`, `unstage_all`, `restore_index` |
| Cleanup | [`src-tauri/src/review_commit.rs:115`](../../src-tauri/src/review_commit.rs#L115) | `finish_cleanup` |
| The commands | [`src-tauri/src/commands.rs:577`](../../src-tauri/src/commands.rs#L577) | `reviewed_commit_preflight`, `prepare_reviewed_commit`, `abort_reviewed_commit`, `commit_reviewed_changes` |

## Code

The commit object is recorded before `HEAD` moves, so a retry can't commit twice
([`src-tauri/src/review_commit.rs:349`](../../src-tauri/src/review_commit.rs#L349)):

```rust
let parents = head_commit.iter().collect::<Vec<_>>();
// Record the exact commit object before updating HEAD. A retry after a cleanup
// failure (or process restart) can recognise it and perform only tag cleanup.
let candidate = repo.commit(None, &signature, &signature, &message, &tree, &parents)?;
state.commit = Some(candidate.to_string());
save_preparation(repo, &state)?;
let commit_id = repo.commit(
    Some(&state.head_ref),
    &signature,
    &signature,
    &message,
    &tree,
    &parents,
)?;

finish_cleanup(repo, &state, &commit_id.to_string())
```

A failed preparation restores only what it wrote
([`src-tauri/src/review_commit.rs:271`](../../src-tauri/src/review_commit.rs#L271)):

```rust
if let Err(error) = prepared {
    // Restore only the index state this preparation last wrote. Another process's
    // newer staging is never replaced, and its index.lock is never removed.
    restore_index(repo, original.as_deref(), expected.as_deref())?;
    return Err(error);
}
```

## Decisions

- **Commit what was reviewed, nothing else.** The point of the review is knowing what you
  checked; the commit holds exactly that, and the rest waits in the working tree.
- **Flags and ignores exclude.** A reviewed hunk with an open concern on it is not ready
  to commit, and an ignored one was never reviewed.
- **Never trust staging you didn't make.** Existing staged work is unstaged only on a
  confirmed `y`, and every later step checks the index and `HEAD` are what it prepared.
- **Recoverable at every step.** The preparation lives on disk in the git directory, and
  the commit oid is recorded before the branch moves, so a crash or a storage failure
  never produces a second commit.
- **Worktree only.** Committed history has nothing to stage; the command is disabled there
  and the dialog refuses again defensively.

## Tests

- `src-tauri/src/review_commit.rs`: `prepare_refuses_existing_staged_changes_without_confirmation`,
  `prepare_stages_only_reviewed_hunks`, `prepare_excludes_flagged_reviewed_hunks`,
  `abort_unstages_prepared_content`, `commit_clears_only_committed_reviewed_tags`,
  `prepare_stages_reviewed_deletion_hunk`, `prepare_stages_reviewed_binary_modify`,
  `binary_unit_excluded_when_ignored`.
- `src-tauri/src/review_commit_regression_tests.rs`: an index lock fails preparation
  without changes; a missing git identity keeps staged content for a retry; an externally
  changed index or `HEAD` is rejected; abort refuses to unstage newer changes; later
  worktree edits survive; a cleanup failure reports the created commit and a retry only
  cleans up; rollback never replaces newer staging from another process; switching
  branches at the same commit invalidates the preparation; an unborn repository can
  commit; reviewed renames and untracked files.

## To change

- **The message template:** `commitTemplate` in `CommitReviewedHost.tsx`.
- **What is eligible:** `reviewed_hunks` in `review_commit.rs`, using the same coverage
  helpers as the review sections.

## See also

- [Marks](marks.md): what "reviewed" means for a hunk.
- [Comparisons](comparisons.md): why this is worktree only.
- [Data and files](../5-development/data-and-files.md): `review-me-prepared.json`.
