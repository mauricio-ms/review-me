# Repository search

> `C-x p g` searches the text of every file in the revision under review, Emacs's
> `project-find-regexp` style. Matches are listed in the minibuffer as
> `path:line: text`, each previewed as you move. `RET` opens the one you pick, and `M-,`
> brings you back.

## What happens

- **`C-x p g`** (`M-x grep`) opens a picker below the buffers. Its rows are
  `path:line: matching text`, with the matches highlighted. Each new search starts with
  an empty query.
- **Literal, smart case.** Spaces and punctuation match themselves: `user.name(` finds
  that exact text. Case is ignored until the query has a capital.
- **Three characters first.** A shorter query says how many characters are still needed
  and searches nothing. Characters are counted as you see them, so an emoji counts once.
- **Typing keeps the picker still.** The last results and the selected row stay, and so
  does the picker's height, until the new results arrive. Edits close together become
  one search, and a row from the old results can't be opened while they're on screen.
- **`C-n` / `C-p`** (or the arrows) move the selection. After a short rest, the selected
  match [previews](picker-previews.md) in the window it would open in. The input keeps
  the keyboard.
- **`RET`** (or a click) opens the match at its line and column and closes the picker.
  From project mode it opens in the window you searched from. From the diff or the log it
  opens the project buffer. The [tree](../2-project/file-tree.md) opens the file's
  folders and selects it. If you were showing changed files only and the match is in a
  file the change didn't touch, the tree switches to all files. **`M-,`** goes back to
  where the search started.
- **`C-g`** or `ESC` stops the search and closes the picker without moving.
- **`M-n`** puts the symbol at the cursor into the query.
- **Scope.** The button on the prompt switches between the whole **repository** and the
  **changed files**. Changed files means their whole current content, unchanged lines
  included. Deleted files have nothing on this side and are left out.
- **The reviewed revision.** A branch or commit review searches that revision's
  committed tree, named above the results, even when something else is checked out or an
  old-side file is open. The working tree searches tracked files plus untracked files
  git doesn't ignore.
- **Bounds.** At most 1,000 matching lines, and the picker says when it stopped there.
  Files over 2 MiB, lines over 16 KiB, binary or invalid text, symlinks and unreadable
  files are skipped, and the skips are counted.
- Switching to another comparison or repository closes the search.

## How it works

1. **Opening.** `openGrep` records a `GrepContext`: the repository, the
   `comparisonEpoch`, the revision (`ambientSource`, the comparison's new side), the
   project window it was opened from, and the place to return to (`currentPlace`). Then
   it opens a `grep` minibuffer request, which `GrepPrompt` draws.
2. **Editing.** `editGrep` cancels whatever is running (`invalidate`) and waits 150 ms
   before calling `runGrep`. It leaves `results` on screen and sets `status` to
   `loading`.
3. **Asking.** `runGrep` gives each search a fresh UUID, sends `search_repo` with
   `only` set to the changed paths for the changed-files scope, and keeps the reply
   only if its ticket is still the latest and `current(context)` still holds. The
   selection follows the same `path:line` into the new results.
4. **Searching.** `search_repo` runs `grep::search` on a blocking worker. The search
   lists the revision's files (`fuzzy::repo_files`), escapes the query into a regex that
   ignores case unless the query has a capital, and reads each file within the bounds.
   It returns match ranges in UTF-16 units, the units JavaScript and CodeMirror use, and
   checks its cancellation token between files and lines.
5. **Cancelling.** `SearchRegistry` keeps a token per search id. `cancel_repo_search`
   sets it, and it also remembers recently cancelled ids, so a cancellation that arrives
   before its search starts still counts.
6. **Accepting.** `visitGrepHit` records the jump from the context's origin, closes the
   picker, points the project at the revision, switches the tree to all files when the
   file is unchanged, picks the window and calls `visitFile` and `revealInTree`.
7. **Invalidation.** Subscriptions to the minibuffer and the repo store discard the
   search when the picker is closed or replaced, or when the repository, the comparison
   or its revision changes.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Open, edit, run, accept | [`src/lib/grep.ts:152`](../../src/lib/grep.ts#L152) | `openGrep`, `editGrep`, `runGrep`, `visitGrepHit`, `grepCharsRemaining` |
| The picker | [`src/components/GrepPrompt.tsx:25`](../../src/components/GrepPrompt.tsx#L25) | `GrepPrompt` |
| Its state | [`src/state/grep.ts`](../../src/state/grep.ts) | `useGrepStore`, `GrepContext` |
| The search | [`src-tauri/src/grep.rs:148`](../../src-tauri/src/grep.rs#L148) | `search`, `MAX_FILE_BYTES`, `MAX_LINE_BYTES`, `MAX_HITS` |
| Cancellation | [`src-tauri/src/grep.rs:66`](../../src-tauri/src/grep.rs#L66) | `SearchRegistry` |
| The commands | [`src-tauri/src/commands.rs:31`](../../src-tauri/src/commands.rs#L31) | `search_repo`, `cancel_repo_search` |

## Code

A reply counts only while it is the latest ticket and the context still matches what's
on screen ([`src/lib/grep.ts:33`](../../src/lib/grep.ts#L33)):

```ts
function current(context: GrepContext): boolean {
  const repo = useRepoStore.getState();
  return useGrepStore.getState().context === context &&
    useMinibufferStore.getState().request?.kind === "grep" &&
    repo.repoPath === context.repo && repo.comparisonEpoch === context.epoch &&
    sameSource(ambientSource(repo.diff?.comparison).source, context.choice.source);
}
```

Literal text with smart case, built once per search
([`src-tauri/src/grep.rs:170`](../../src-tauri/src/grep.rs#L170)):

```rust
let matcher = RegexBuilder::new(&regex::escape(&request.query))
    .case_insensitive(!request.query.chars().any(char::is_uppercase))
    .build()
    .map_err(|e| AppError::Repo(format!("cannot search for this text: {e}")))?;
```

## Decisions

- **Literal, not regex.** In a code review you mostly search for a name or a snippet you
  just read, and a typed `(` or `.` should match itself. Swiper inside a file is where
  regexps are.
- **A picker, not a results buffer.** The search is something you pass through on the
  way to a file. A persistent buffer would need managing, and `M-,` already brings you
  back.
- **The reviewed revision, never the checkout.** A branch review that searched the working
  tree would show code that isn't under review.
- **Three characters.** One or two letters match almost every line of a large repository.
- **Keep the old rows while updating.** A picker that blanked on every keystroke would
  flicker and lose the selection; old rows stay visible but can't be opened.

## Tests

`tests/grep.tsx` (`npm run test:grep`): the picker opens full width below the buffer;
moving previews without taking focus; the three-character minimum, counted in Unicode
characters; debounced edits; rows, selection and height kept during updates; failed
updates; `RET` from the diff, the log, a project file, a secondary window, the tree;
unchanged results switch to all files; `C-g` and `ESC` cancel backend work and late
replies; the changed-files scope; query edits, repository and revision changes and a
replaced minibuffer all invalidate; `M-n` uses the symbol at the cursor.
`src-tauri/src/grep/tests.rs`: `literal_smart_case_ranges_and_order_are_stable`,
`worktree_includes_tracked_and_untracked_but_ignores_ignored_files`,
`committed_search_reads_the_requested_tree_even_on_a_dirty_different_branch`,
`changed_file_scope_is_an_intersection_and_empty_means_no_files`,
`bounds_are_reported_and_exactly_a_thousand_hits_is_not_truncated`,
`symlinks_do_not_search_outside_the_repo_in_either_snapshot`,
`invalid_requests_fail_and_cancelled_searches_do_no_file_reads`,
`cancellation_handles_running_early_late_and_replaced_requests`.

## To change

- **The limits:** `MAX_FILE_BYTES`, `MAX_LINE_BYTES` and `MAX_HITS` in `grep.rs`.
- **The minimum query:** `grepCharsRemaining` in `lib/grep.ts`.
- **The debounce:** the 150 ms timeout in `editGrep`.

## See also

- [The file finder](fuzzy-finder.md): find a file by its name.
- [Search](search.md): search within a file, the diff or the log.
- [Picker previews](picker-previews.md): how a match is shown before you open it.
