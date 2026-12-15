# Notes

> While reviewing a commit, a note says what to fix: on lines, on a whole file, or on the
> commit as a whole. Notes ride on flags, and every commit's notes are written to Markdown
> as you make them, with the code each one is about, ready to hand back to an agent.
> `M-x export` bundles a branch's notes into one file.

## What happens

- **`M-x note`** opens a small Markdown editor (with Vim keys) on what is under the
  cursor: in the diff, the selected lines, a line, a hunk, a whole file on its row, or the
  commit on its own rows; in the project buffer, the selection or the cursor's line (on
  the side the file reads), or in the tree the file at the cursor.
  **`M-x note-file`** notes the whole file at point from any row or window, and
  **`M-x note-commit`** the commit under review from anywhere.
- **A note is a flag's text.** On lines already flagged, `M-x note` edits that flag's
  note; otherwise saving flags the lines with it. There is one note per file and one per
  commit.
- **In the editor:** `C-c C-c` (or `C-RET`, or Vim's `:wq` / `:x`) saves and closes;
  `C-c C-k` (or `:q!`) discards the edit; `:w` saves and keeps editing; `:q` refuses to
  drop unsaved changes. A failed save keeps the edit for a retry.
- **An empty note clears the text**; the flag stays. `u` removes both, after asking
  `(y or n)`.
- **In the diff**, a note shows as a row under the first hunk it touches, a whole-file
  note first under its file row, and the commit's notes under the commit row. Notes stay
  visible while their hunk is folded. Double-click a note row to edit it.
- **Notes are for commit review.** `M-x note` and its siblings are available only while a
  single commit is the [comparison](comparisons.md), because a note belongs to a commit
  and is exported with it.
- **Exports, as you go.** Every commit with notes has
  `.review-me/notes/commits/<full-oid>.md`, indexed in `.review-me/notes/README.md`. Each
  has YAML front matter (commit, parent, subject, author, date, note count), a short
  preamble for the reader, the commit message, the commit's own notes ("The commit as a
  whole"), then each file's notes in diff order, a whole-file note heading its file. Each
  line note is titled by its line range and followed by the commit's own diff over those
  lines, so a reader working at a later `HEAD` can find the code even after it moved.
- **`M-x export`** writes every note on the commits the [commits buffer](commits-buffer.md)
  lists, oldest commit first, to `.review-me/notes/branches/<branch>.md`: one file to hand
  to an LLM. The echo area says `5 notes on 2 commits → .review-me/notes/branches/feature.md`.
- The files are generated and never read back: edit notes in the app.
- [Resolved](resolving-flags.md) notes drop out of the exports.

## How it works

1. **The target.** `openNoteEditor` reads the target through `diffTarget()` in the diff
   (`lib/diff-view.ts`) or `viewerNoteTarget()` / `projectFileNoteTarget()` in the project
   buffer. `flagAt` finds the flag already there: same range first, else the first one
   overlapping; for a file or the commit, the one there is. `NoteEditorHost` opens on that
   flag, or on the bare target.
2. **Saving.** `saveNote` either edits the flag in place with `set_flag_note` (same id,
   anchor and creation time; a blank note clears it) or, the first time, creates the flag
   with `add_flag_tag` and the note. Re-flagging lines through `addFlag` passes an existing
   note on, because `add_flag` replaces a flag on the same range.
3. **Sides.** A line note uses the `new` or `old` side; a whole-file note is a `file`-side
   flag, which claims every hunk of the file for **Flagged** without tinting its lines; a
   commit note is a `commit`-side flag with an empty file (`COMMIT_TARGET`). See
   [anchoring](anchoring.md).
4. **The projection.** Every command that can change a commit's flags (`add_flag_tag`,
   `set_flag_note`, `remove_tag`, `clear_tags`, `unmark_range`) calls `sync_notes`, which
   regenerates that commit's document (or removes it once there are no notes) and the
   index; `resolve_flags` does the same for its whole batch with `sync_commits`. The mark
   is already saved, so a failed export is logged, never fatal.
5. **Excerpts.** `diff_excerpt` takes the commit's own diff lines over the note's range,
   hunk header first; for code the commit didn't touch, `code_excerpt` takes the lines from
   the commit's (or its parent's) tree. Excerpts are capped at 60 lines; the rest is
   counted.
6. **Deterministic.** Dates come from the commit, never the clock, and
   `write_if_changed` writes only when the content differs, so regenerating an unchanged
   review rewrites nothing. Headings inside notes are demoted below the document's own, and
   fences are made longer than any backtick run in the content.
7. **The bundle.** `notes::export` walks the same range as the log
   (`commits::resolve_range`), oldest first, renders each noted commit, and writes the
   bundle only when there is something in it.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Opening the editor | [`src/lib/notes.ts:92`](../../src/lib/notes.ts#L92) | `openNoteEditor`, `openFileNoteEditor`, `openCommitNoteEditor`, `flagAt`, `notesAvailable` |
| The commit target | [`src/lib/notes.ts:26`](../../src/lib/notes.ts#L26) | `COMMIT_TARGET` |
| `M-x export` | [`src/lib/notes.ts:117`](../../src/lib/notes.ts#L117) | `exportNotes` |
| The editor | [`src/components/NoteEditorHost.tsx:83`](../../src/components/NoteEditorHost.tsx#L83) | `NoteEditorHost`, `HINT` |
| Vim's `:w`, `:wq`, `:q!` | [`src/editor/vim-modal.ts:29`](../../src/editor/vim-modal.ts#L29) | `claimModalEditor`, `defineModalEditorVim` |
| Saving | [`src/lib/review-actions.ts:231`](../../src/lib/review-actions.ts#L231) | `saveNote` |
| Note rows in the diff | [`src/components/DiffBuffer.tsx:309`](../../src/components/DiffBuffer.tsx#L309) | `placeNotes` |
| Editing in place | [`src-tauri/src/tags.rs:452`](../../src-tauri/src/tags.rs#L452) | `set_flag_note` |
| Keeping exports current | [`src-tauri/src/commands.rs:51`](../../src-tauri/src/commands.rs#L51) | `sync_notes` |
| The export | [`src-tauri/src/notes.rs:121`](../../src-tauri/src/notes.rs#L121) | `sync_commit`, `sync_commits`, `export`, `gather` |
| Rendering | [`src-tauri/src/notes.rs:443`](../../src-tauri/src/notes.rs#L443) | `render_commit`, `render_bundle`, `render_body`, `render_index` |
| Excerpts | [`src-tauri/src/notes.rs:366`](../../src-tauri/src/notes.rs#L366) | `diff_excerpt`, `code_excerpt`, `EXCERPT_MAX_LINES` |

## Code

Saving a note: onto its flag, or the first time by flagging the lines with it
([`src/lib/review-actions.ts:231`](../../src/lib/review-actions.ts#L231)):

```ts
export async function saveNote(edit: NoteEdit, text: string): Promise<string | null> {
  const t = target();
  if (!t) return null;
  const note = text.trim() === "" ? null : text.trimEnd();
  const { file, lo, hi, kind, side } = edit.target;
  if (edit.flagId) {
    apply(t, await setFlagNote(t.repo, t.scope, edit.flagId, note));
    return isCurrent(t) ? edit.flagId : null;
  }
  if (!note) return null;
  const store = await addFlagTag(t.repo, t.scope, file, lo, hi, kind, side, note, null);
  // …
```

Every flag-changing command keeps the commit's document current
([`src-tauri/src/commands.rs:51`](../../src-tauri/src/commands.rs#L51)):

```rust
fn sync_notes(root: &Path, scope: &ReviewScope) {
    if let ReviewScope::Commit { oid } = scope {
        if let Err(e) = notes::sync_commit(root, oid) {
            eprintln!("failed to export notes for {oid}: {e}");
        }
    }
}
```

The preamble each commit document opens with
([`src-tauri/src/notes.rs:443`](../../src-tauri/src/notes.rs#L443)):

```rust
let _ = writeln!(
    md,
    "{}",
    blockquote(&format!(
        "Review notes on commit `{}`, {range}. Each note is a fix to make. Line numbers \
         are the commit's own (a *removed* range, its parent's); the code may have moved \
         since, so find it by the excerpt rather than by the numbers. See the commit \
         with `git show {}`. Generated by review-me — edit notes in the app.",
        c.short_oid, c.oid
    ))
);
```

## Decisions

- **Notes ride on flags.** There is no separate note store: notes get anchoring, the
  Flagged section, `u` and resolution for free.
- **A projection, never read back.** The tag store is the source of truth; the Markdown is
  regenerated from it, so there is no merge problem between the two.
- **Excerpts, not line numbers.** The reader (an agent) works at a later `HEAD`, where the
  numbers have drifted; the commit's own diff lines let it find the code.
- **Deterministic output.** Dates from the commit and write-only-on-change mean an
  unchanged review never churns the files.
- **Commit review only.** A note is a fix left for a specific commit; in the working tree
  you can just edit the code.

## Tests

- `src-tauri/src/notes.rs`: `renders_a_commit_document_with_excerpts_for_every_kind_of_note`,
  `regenerating_is_stable_and_the_last_note_removes_the_files`, `a_root_commit_has_no_parent`,
  `export_bundles_a_branchs_notes_oldest_first`, `demotes_headings_outside_code_fences_only`,
  `fences_outrun_backticks_in_the_content`, `yaml_strings_survive_quotes_and_colons`.
- `src-tauri/src/commands_tests.rs`: `flag_edit_resolve_and_export_use_the_actual_command_composition`,
  `removing_or_clearing_the_last_note_updates_generated_documents`,
  `a_failed_note_projection_preserves_the_saved_flag_and_export_can_repair_it`,
  `worktree_marks_do_not_generate_committed_note_documents`.
- `src-tauri/src/tags.rs`: `set_flag_note_edits_in_place_and_clears_blank_notes`,
  `a_commit_note_belongs_to_its_commit_alone`.
- `tests/review.tsx`: empty notes create nothing; a first note creates a flag; `C-c C-c`
  saves; discarding keeps the saved text; write failures keep the edit; file notes reject
  a revision outside the comparison.

## To change

- **The document's layout:** `render_commit`, `render_bundle` and `render_body` in
  `notes.rs`; bump `FORMAT_VERSION` when the structure changes.
- **Excerpt length:** `EXCERPT_MAX_LINES`.
- **The editor's keys:** the `editor` scope in `lib/keymap.ts`; Vim's ex commands in
  `editor/vim-modal.ts`.

## See also

- [Marks](marks.md): flags, and `u` asking before a note goes.
- [Resolving flags](resolving-flags.md): closing a note once it's fixed.
- [Data and files](../5-development/data-and-files.md): the `.review-me/notes/` layout.
