# Resolving flags

> Once an agent has fixed what you flagged and you have checked the fix, `x` resolves the
> flag: it leaves the review and the exports, but its note and anchor are archived, not
> deleted. It works on one note, a file, lines, a commit, or a selection of commits, in
> the diff, the log and the project buffer.

## What happens

- **In the diff buffer**, `x` (or `M-x resolve`) resolves:

  | Cursor on | Resolves |
  | --- | --- |
  | a note row | exactly that note's flag |
  | a file row | every flag on the file, on either side |
  | a hunk or a line | the flags overlapping it, on the same side |
  | a `v` selection | the flags overlapping the selected lines |
  | the commit's row | the notes on the commit as a whole |

- **In the commits buffer**, `x` resolves every flag on the commit under the cursor, or on
  every commit of a `v` selection. Selected rows are highlighted and the header counts
  their commits and flags.
- **In the project buffer**, `x` (or `M-x resolve`) resolves in the comparison on screen:
  in the tree, every flag on the file at the cursor (a folder says `Not on a file`); in a
  file, the flags touching the visual selection, else every flag on the file, on either
  side; in an image, the image's. These mirror what `u` takes there.
  `Resolve 2 flags in src/Order.java?`, or `… in the selected lines of src/Order.java?`.
- **It always asks first**, in the minibuffer:
  `Resolve 12 flags across 4 selected commits? (y or n)`, or
  `Resolve 1 flag in src/Order.java?`. `y` resolves the whole batch; `n`, `ESC` or `C-g`
  cancels and keeps the selection. `RET` does not confirm.
- With nothing to resolve, the echo area says `No flags here to resolve` and nothing is
  asked.
- After a resolution in the diff, the selection ends and the cursor moves on to the next
  remaining flag, unfolding its file if needed, so repeated `x` walks the concerns.
- **Resolved flags leave everything but the history.** They stop counting in the review
  and drop out of the [notes export](notes.md). Reviewed and ignored marks underneath
  keep their state, so a unit you reviewed before flagging is reviewed again.
- There is no undo.

## How it works

1. **Each buffer registers its handler.** `DiffBuffer` and `LogBuffer` call
   `setResolveHandler`, so `x` and `M-x resolve` (`resolveAtCursor`) use the buffer's own
   cursor and selection.
2. **Exact identities.** The diff picks flags from the marks on screen; the log asks the
   backend for the selected commits' flags (`flags_for_commits`), so the prompt can count
   them. Each flag is sent as `{scope, id}`.
3. **Confirm once.** `confirmAndResolve` asks `Resolve n flags …?` through the minibuffer's
   `confirm` prompt. An answer given after the repository, comparison or log range changed
   resolves nothing.
4. **Validate, then write once.** `tags::resolve_flags` checks that every `{scope, id}` is
   still an active flag before touching anything, so a flag removed meanwhile can't
   partially resolve a batch. It then moves each flag into `resolvedFlags` with a
   `resolvedAt` time, in one write.
5. **Exports follow.** The `resolve_flags` command rewrites the notes of every commit in
   the batch through `notes::sync_commits`, which opens the repository once and rewrites
   the notes index once. It returns the marks of the scope on screen.
6. **Rows follow.** `refreshCommitReviews` updates the affected commits' badges in the log.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Confirm and resolve | [`src/lib/resolve-flags.ts:27`](../../src/lib/resolve-flags.ts#L27) | `confirmAndResolve` |
| `x` and `M-x resolve` | [`src/lib/resolve-flags.ts:14`](../../src/lib/resolve-flags.ts#L14) | `setResolveHandler`, `resolveAtCursor` |
| In the project buffer | [`src/lib/project-review.ts`](../../src/lib/project-review.ts) | `resolveFile`, `resolveHere`, `resolveInProject` |
| In the diff | [`src/components/DiffBuffer.tsx:1058`](../../src/components/DiffBuffer.tsx#L1058) | `doResolve`, `rowForFlag` |
| In the log | [`src/components/LogBuffer.tsx:328`](../../src/components/LogBuffer.tsx#L328) | `doResolve` |
| The archive | [`src-tauri/src/tags.rs:480`](../../src-tauri/src/tags.rs#L480) | `resolve_flags`, `ResolvedFlag`, `FlagRef`, `flags_for_commits` |
| The command | [`src-tauri/src/commands.rs:324`](../../src-tauri/src/commands.rs#L324) | `resolve_flags` |
| Rewriting exports | [`src-tauri/src/notes.rs:127`](../../src-tauri/src/notes.rs#L127) | `sync_commits` |

## Code

Validate every identity, then archive in one write
([`src-tauri/src/tags.rs:480`](../../src-tauri/src/tags.rs#L480)):

```rust
pub fn resolve_flags(root: &Path, flags: &[FlagRef]) -> AppResult<()> {
    if flags.is_empty() {
        return Ok(());
    }
    let mut store = read(root)?;
    let selected: HashSet<_> = flags.iter().map(|f| (f.scope.clone(), f.id.clone())).collect();
    for (scope, id) in &selected {
        if !store.flags.iter().any(|f| f.id == *id && f.anchor.scope == *scope) {
            return Err(AppError::Tag(format!("flag {id} is no longer active in this comparison")));
        }
    }
    let resolved_at = now_millis();
    store.flags.retain(|flag| {
        if selected.contains(&(flag.anchor.scope.clone(), flag.id.clone())) {
            store.resolved_flags.push(ResolvedFlag { flag: flag.clone(), resolved_at });
            false
        } else {
            true
        }
    });
    write(root, &store)
}
```

The log asks the backend for the exact flags first, so the question can count them
([`src/components/LogBuffer.tsx:328`](../../src/components/LogBuffer.tsx#L328)):

```ts
const flags = await flagsForCommits(repoPath, oids);
const where = visual
  ? `across ${oids.length} selected commit${oids.length === 1 ? "" : "s"}`
  : `on commit ${selected[0].shortOid}`;
if (await confirmAndResolve(repoPath, flags, where, isCurrent)) {
  if (isCurrent()) setVisualAnchorOid(null);
}
```

## Decisions

- **Archive, don't delete.** A resolved note is still the record of what was wrong and
  when it was fixed, so it moves to `resolvedFlags` with its anchor and a timestamp.
  `load` scope-filters the archive but never re-anchors it.
- **Unmark is not resolve.** `u` takes marks away as if they were never made; `x` closes a
  concern. Unmarking, re-flagging and `M-x clear` act on active marks only and leave the
  archive alone. Both keys work in every buffer that has marks: the diff, the log, the
  tree, the file viewer and the image view.
- **The project buffer's `x` mirrors its `u`.** A file, not a line, is the unit there, so
  with nothing selected `x` takes the whole file's flags; the question counts them first.
- **Confirm with `y`, never `RET`.** A batch can close dozens of concerns; Emacs's
  `y-or-n-p` makes it a deliberate answer.
- **Identities, not ranges.** The batch names exact flags, so a flag added after the
  question opened is never swept up by it.

## Tests

- `src-tauri/src/tags.rs`: `resolving_multiple_commits_archives_concerns_and_preserves_other_reviews`,
  `invalid_or_changed_flag_identities_never_partially_resolve_a_batch`.
- `src-tauri/src/commands_tests.rs`: `flag_edit_resolve_and_export_use_the_actual_command_composition`,
  `resolving_a_batch_updates_every_commit_and_returns_only_the_requested_scope`.
- `src-tauri/src/notes.rs`: `resolving_notes_across_commits_updates_documents_exports_and_counts`.
- `tests/review.tsx` (`npm run test:review`): `x on a file in project mode asks once, then
  resolves every flag on that file only`, `confirming an old resolve prompt after a
  comparison change resolves nothing`.
- `tests/resolve-flags.tsx` (`npm run test:resolve`): the log's selection extends,
  shrinks, reverses and cancels; cancel keeps the selection and `y` resolves exact
  commits; a write failure keeps the selection; selection follows oids through paging and
  clears on branch changes; diff note, file and line targets; empty selections don't ask;
  changing repository while asked resolves nothing.

## To change

- **What a diff row resolves:** the filter at the top of `doResolve` in `DiffBuffer.tsx`.
- **The question:** `confirmAndResolve` in `lib/resolve-flags.ts`.

## See also

- [Notes](notes.md): what a flag says, and its export.
- [Whole-commit review](whole-commit-review.md): the log's other batch action.
- [The commits buffer](commits-buffer.md): selecting commits.
