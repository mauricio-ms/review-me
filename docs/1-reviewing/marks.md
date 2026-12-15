# Reviewed, flagged and ignored

> Every change starts **to review**. You mark it **reviewed** when you have checked it,
> **flag** it to come back to, or **ignore** it. Marks go on files, hunks or lines, in the
> comparison on screen, and each change moves to its section as you go.

## What happens

| Mark | Glyph | Means | Key |
| --- | --- | --- | --- |
| **Reviewed** | `✓` | "I have checked this." | `r` |
| **Flag** | `⚑` | "Look at this again." A flag can carry a [note](notes.md) (`✎`). | `f` (diff, tree), `!` (a file) |
| **Ignored** | `⊘` | "Not part of this review": a lockfile, a formatting-only change. | `i` |
| — | | Unmark: take every mark off the target. | `u` |

- **In the diff buffer** a key acts on the row under the cursor: a file row means the
  whole file, a hunk row the hunk, a line row that line, and a `v` selection the selected
  lines. On a commit's own row, `r` reviews [the whole commit](whole-commit-review.md).
- **The four sections.** Each unit (a hunk, or a binary file as a whole) sits in exactly
  one section, by precedence **flagged > ignored > reviewed > to review**. A flag is an
  open concern, so it wins even over a review; an ignore takes a unit out of the flow.
- **Reviewed means covered, flagged means touched.** A hunk is reviewed only when reviewed
  marks cover all of its lines, but a flag on any one of its lines claims it for
  **Flagged**. A [note on the whole file](notes.md) claims every hunk of that file without
  tinting its lines.
- A **file is reviewed** when every hunk is; a hunk with no added or removed lines doesn't
  count. Binary files and renames with no edits are reviewed as one unit.
- **Pure deletions are marked on the old side**: the removed lines, as numbered before the
  change. Everything else is marked on the new side.
- **Flagging lines that already have a flag keeps its note.** Re-flagging re-anchors it.
- **`u` asks first whenever it would delete a note**, in every buffer:
  `Unmark and delete the note on src/Foo.java? (y or n)`. `n`, `ESC` or `C-g` keeps
  everything.
- **`u` in the commits buffer takes every mark off a commit** (or the selected ones):
  `Unmark every mark on commit abc1234 and delete the 2 notes? (y or n)`. It always asks.
  One write (`unmark_commits` → `tags::clear_commits`) clears the reviewed, flag and
  ignore marks of those commit scopes, regenerates their exported notes and leaves the
  [resolved archive](resolving-flags.md) alone.
- **In the project buffer, files are reviewed whole.** In the
  [tree](../2-project/file-tree.md), `r`, `f`, `i`, `u` and `x` ([resolve](resolving-flags.md))
  act on the file under the cursor. In the [viewer](../2-project/file-viewer.md), `r` reviews the file, `!` (or
  `M-x flag`) flags the cursor's line or the visual selection, `u` unmarks the
  selection, else the whole file, and `x` resolves the flags there the same way. Lines are marked only on the side the buffer reads, and
  only when it reads the comparison on screen: a file opened at another revision says
  `Marks go on the revision under review, not …`.
- **`M-x clear`** wipes this comparison's reviewed, flag and ignore marks after a
  `y` / `n` confirmation. Other comparisons keep theirs.
- While the diff is on screen, the mode line shows progress, `✓ 12/30 units` (reviewed
  units over all units), and `⚑ 3` when there are flags.

## How it works

1. **The target.** `cursorScope` (or `targetScope`, with a selection) turns the row under
   the cursor into `{file, lo, hi, kind, side}`. Hunks use `hunkTarget`: the new-side span
   for edits, the old-side span for pure deletions. Files use `fileTarget`: a `file`-side
   anchor when binary or hunkless, else the span of its hunks.
2. **The scope.** Every action reads the repository and `scopeForSpec(comparison)`
   together (`target()` in `review-actions.ts`), so a mark can never land in another
   comparison. A reply that arrives after the comparison changed is dropped (`isCurrent`).
3. **The backend writes.** `add_reviewed_tag`, `add_flag_tag` and `add_ignored_tag` build
   an [anchor](anchoring.md) for the range and replace any mark of the same kind on the
   same range, side and scope. `unmark_range` removes every reviewed, flag and ignore mark
   whose range overlaps. Each returns the scope's full `TagStore`, which replaces the
   frontend's.
4. **Whole files** are marked unit by unit (`markEachUnit`): each reviewable hunk on its
   own side, or one `file` anchor. `unmarkWholeFile` sends one `unmark_range` per side the
   file has marks on.
5. **Coverage is derived, never stored.** `coverage.ts` decides from the marks:
   `isHunkReviewed` needs a reviewed mark *covering* the span, `isHunkFlagged` a flag
   *overlapping* it (or a whole-file flag), `isHunkIgnored` an overlapping ignore.
   `sectionForHunk` and `sectionForFile` apply the precedence. The Rust twin,
   `coverage.rs`, computes the same for the commits buffer's progress.

| Where | `r` | `f` | `i` | `u` |
| --- | --- | --- | --- | --- |
| Diff: file row | every unit | the file's span | every unit | every mark on the file (asks for notes) |
| Diff: hunk, line, selection | those lines | those lines | those lines | overlapping marks |
| Diff: commit row | the whole commit (asks) | — | — | the commit's note (asks) |
| Tree | every unit | the file | every unit | every mark on the file |
| Viewer | every unit | `!`: the line or selection | — | the selection, else the whole file |

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Targets of hunks and files | [`src/lib/coverage.ts:106`](../../src/lib/coverage.ts#L106) | `hunkTarget`, `isFileUnit`, `fileTarget` |
| Coverage and sections | [`src/lib/coverage.ts:186`](../../src/lib/coverage.ts#L186) | `isHunkReviewed`, `isHunkFlagged`, `sectionForHunk`, `sectionForFile`, `fileReviewState`, `reviewProgress` |
| Marking actions | [`src/lib/review-actions.ts:44`](../../src/lib/review-actions.ts#L44) | `reviewLines`, `reviewWholeFile`, `ignoreWholeFile`, `addFlag`, `addIgnore`, `unmarkLines`, `unmarkWholeFile` |
| Asking before deleting a note | [`src/lib/review-actions.ts:120`](../../src/lib/review-actions.ts#L120) | `mayDeleteNotes`, `yOrN` |
| Diff buffer keys | [`src/components/DiffBuffer.tsx:1019`](../../src/components/DiffBuffer.tsx#L1019) | `doReview`, `doUnmark`, `doFlag`, `doIgnore`, `cursorScope` |
| Project buffer keys | [`src/lib/project-review.ts:66`](../../src/lib/project-review.ts#L66) | `reviewFile`, `flagFile`, `ignoreFile`, `unmarkFile`, `flagHere`, `unmarkHere`, `sideRead` |
| `u` in the log | [`src/lib/whole-commit.ts`](../../src/lib/whole-commit.ts) | `unmarkWholeCommits` → `unmark_commits` → `tags::clear_commits` |
| `M-x clear` | [`src/components/ConfirmClearHost.tsx:16`](../../src/components/ConfirmClearHost.tsx#L16) | `ConfirmClearHost`, `clearActiveComparisonTags` |
| Writing marks | [`src-tauri/src/tags.rs:327`](../../src-tauri/src/tags.rs#L327) | `add_reviewed`, `add_flag`, `add_ignored`, `unmark_range`, `clear_scope` |
| Progress in Rust | [`src-tauri/src/coverage.rs`](../../src-tauri/src/coverage.rs) | `summarize`, `covers`, `overlaps` |
| The frontend's marks | [`src/state/tags.ts`](../../src/state/tags.ts) | `useTagsStore` |

## Code

Section precedence for a hunk ([`src/lib/coverage.ts:258`](../../src/lib/coverage.ts#L258)):

```ts
export function sectionForHunk(
  reviewed: ReviewedTag[],
  flags: FlagTag[],
  ignored: IgnoredTag[],
  file: string,
  hunk: Hunk,
): ReviewSection {
  if (isHunkFlagged(flags, file, hunk)) return "flagged";
  if (isHunkIgnored(ignored, file, hunk)) return "ignored";
  if (isHunkReviewed(reviewed, file, hunk)) return "reviewed";
  return "toReview";
}
```

A flag needs only to touch a hunk, and a whole-file note claims them all
([`src/lib/coverage.ts:226`](../../src/lib/coverage.ts#L226)):

```ts
export function isHunkFlagged(flags: FlagTag[], file: string, hunk: Hunk): boolean {
  const t = hunkTarget(hunk);
  if (!t) return false;
  return overlapsSide(flags, file, t.lo, t.hi, t.side) || coversFile(flags, file);
}
```

`u` removes every overlapping mark of any kind, on one side of one file, in one scope
([`src-tauri/src/tags.rs:547`](../../src-tauri/src/tags.rs#L547)):

```rust
let overlaps = |anchor: &Anchor| {
    if anchor.file != file || anchor.side != side || anchor.scope != *scope {
        return false;
    }
    match side {
        AnchorSide::File | AnchorSide::Commit => true,
        _ => anchor.start_line <= end && anchor.end_line >= start,
    }
};
store.reviewed.retain(|t| !overlaps(&t.anchor));
store.flags.retain(|t| !overlaps(&t.anchor));
store.ignored.retain(|t| !overlaps(&t.anchor));
```

## Decisions

- **Reviewed is per unit, everything else derived.** Only marks are stored; whether a
  hunk, file or comparison is done is computed from them every time, so the two can't
  disagree.
- **Covering for reviewed, touching for flags.** Half-reviewing a hunk doesn't make it
  reviewed, but one suspicious line is enough to make the hunk a concern.
- **A flag outranks a review.** A unit you reviewed and then flagged is still a concern.
  When the flag is later [resolved](resolving-flags.md), the review underneath is still
  there.
- **Project mode reviews files, not lines.** Reading a file whole, the natural verdict is
  on the file. Lines can still be flagged, because a flag points at something specific.
- **Ask before a note goes.** A note is writing nothing can bring back, so `u` confirms in
  the minibuffer whenever it would delete one, and never otherwise.

## Tests

- `tests/coverage.ts` (`npm run test:coverage`): a hunk needs its complete span; pure
  deletions use old lines; flags overlap while reviews cover; section precedence; a
  whole-file note flags every hunk; binary files need a file mark; progress counts hunks
  and binary files.
- `tests/review.tsx` (`npm run test:review`): marking from the diff updates the section;
  rename-only rows; unmark confirmation and cancellation; whole-file review splits sides;
  failed writes keep state; re-flagging keeps the note; late writes from a previous
  comparison can't replace the current marks.
- `tests/whole-commit.tsx` (`npm run test:whole-commit`): `u in the log asks first, naming
  the notes it takes; n changes nothing, y unmarks the selection`, `u in the log asks
  plainly when no note goes, and reports a failed write`.
- `src-tauri/src/commands_tests.rs`:
  `unmarking_commits_clears_only_their_marks_and_documents_and_keeps_the_archive`.
- `src-tauri/src/tags.rs`: `remove_deletes_tag`, `clear_all_removes_everything`,
  `unmark_range_removes_all_overlapping_tag_kinds`, `add_ignored_then_remove`.
- `src-tauri/src/coverage.rs`: `hunk_targets_pick_the_reviewed_side`,
  `buckets_units_by_flag_ignore_review_precedence`,
  `a_whole_file_note_flags_every_hunk_and_a_commit_note_none`,
  `a_partial_review_does_not_cover_the_hunk`.

## To change

- **Section precedence:** `sectionForHunk` and `sectionForFile` in `coverage.ts`, and the
  same rules in `coverage.rs`: keep the two in step.
- **What a key marks on a row:** `cursorScope` in `DiffBuffer.tsx`.
- **Project-mode keys:** `project-review.ts`, wired from `ProjectTree.tsx` and the viewer
  keymap.

## See also

- [Anchoring](anchoring.md): how a mark stays on its code.
- [Notes](notes.md): what a flag can say.
- [Resolving flags](resolving-flags.md): closing a concern once it's fixed.
