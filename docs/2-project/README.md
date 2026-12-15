# The project buffer

> The change in context: a read-only file tree and a syntax-highlighted viewer over the
> whole repository, at the revision under review. Every file you open stays open as a
> buffer of its own, and each buffer knows which revision it was read from.

## What happens

- **`RET` in the diff** opens the file under the cursor here, at that line, with the
  [file tree](file-tree.md) at the left and the [viewer](file-viewer.md) beside it.
  `M-x project` or `C-x b project` switches to it from anywhere; `q` in the tree or a
  file goes back to the diff.
- **The tree exists only here.** The diff, the commits buffer and help never show it. A
  file opened beside the diff with `o` keeps you in the diff, with no tree.
- **It reads the revision under review**, never silently the checkout:

  | Comparison | The tree and new files read | A deleted file opens at |
  | --- | --- | --- |
  | Working tree | the working tree | `HEAD` |
  | Branches | the target branch's tip | the merge base |
  | Commit | the reviewed commit | its first parent |

  The viewer's header names the revision whenever it isn't the working tree, for example
  `feature@e780b4a` or `master@1a2b3c4 (merge-base)`.
- **Files are buffers.** Opening a file never replaces another: `C-x b` lists every open
  file (Emacs-uniquify style, `Item.java<model>`, `Item.java<9fceb02>`), `C-x k` kills the
  selected window's file, `C-x ←` / `C-x →` walk back and forward through what the window
  showed. The same path at two revisions is two buffers.
- **Buffers follow the comparison.** On a refresh, working-tree files are re-read; a file
  at a branch's tip follows the branch when it gets new commits; files from a review that
  is over (another comparison) are closed.
- **Switching away and back keeps your layout.** Going to the diff, the log or help from
  here gives that buffer the whole frame, as magit's status does; coming back
  (`M-x project`, `RET` on a file, `C-x b`, `M-,`, `C-x ←`) puts your windows back as you
  left them.
- **Opening a repository** starts with no file open ("no file open"), which only ever
  shows in the main window, beside the tree that takes the keyboard for it.
- Each window remembers where it was in each file (cursor and top line), so switching
  back returns to the same place.

## How it works

1. **The revision.** `useProjectStore.source` (`ProjectSource`: `worktree` or
   `{commit, oid}`) is what the tree and the [fuzzy finder](../3-navigation/fuzzy-finder.md)
   list. `applyComparison` points it at `ambientSource(comparison)`; after that it follows
   the revision of the file in the selected window, so a deletion opened at the old side
   puts the tree there too. Changing it drops cached directory listings, not which
   folders are open.
2. **Opening.** Every gesture ends in `visitFile(path, choice, at?)`, Emacs's
   `find-file`: `bufferFor` finds the buffer already open for `(revision, path)`, else
   adopts the tree's preview of it, else creates a `FileBuffer` and reads it with
   `read_file`. It is shown in `targetWindow()`: the selected window when it shows the
   project buffer or a file, else the main window, so from the diff or the log it opens
   the project buffer.
3. **The side picks the revision.** `openFileFromDiff(path, side, line)` uses
   `sideChoice(side)`: `ambientSource` for the new side, `baseSource` for the old side,
   the only revision that still has a deleted file.
4. **Reading.** `revision::read_file` reads from the working tree (refusing paths outside
   the repository and symlinks that leave it) or from a commit's tree, and rejects
   invalid UTF-8. Raster images go through `read_image` instead (see [images](images.md)).
5. **Reconciling.** `reconcileFileBuffers` runs on every `applyComparison`: buffers whose
   revision the new comparison still reads stay (working-tree ones re-read), buffers whose
   revision moved under a refresh are re-pointed in place (same id, so their windows stay),
   and the rest are killed.
6. **Project mode** (`inProjectMode`) is the main window showing the project buffer. The
   tree is always mounted, hidden outside project mode, so it keeps its cursor and folds.
   Leaving for the diff stashes the project's windows (`useWindowStore.stash`), and any
   way back restores them (see [windows and buffers](../3-navigation/windows-and-buffers.md)).

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| A file buffer | [`src/state/files.ts:12`](../../src/state/files.ts#L12) | `FileBuffer`, `useFilesStore`, `newFileBufferId` |
| Opening a file | [`src/lib/project.ts:307`](../../src/lib/project.ts#L307) | `visitFile`, `bufferFor`, `openFileInProject` |
| From the diff, at a side | [`src/lib/project.ts:438`](../../src/lib/project.ts#L438) | `openFileFromDiff`, `sideChoice` |
| Following the comparison | [`src/lib/project.ts:461`](../../src/lib/project.ts#L461) | `reconcileFileBuffers` |
| The project's revision | [`src/state/project.ts`](../../src/state/project.ts) | `useProjectStore`, `source`, `sourceLabel` |
| New and old revisions | [`src/lib/project.ts:52`](../../src/lib/project.ts#L52) | `ambientSource`, `baseSource`, `useProjectSource` |
| Switching to project mode | [`src/lib/windows.ts:205`](../../src/lib/windows.ts#L205) | `showProject`, `targetWindow`, `bringBackProject` |
| Buffers and their names | [`src/lib/buffers.ts:23`](../../src/lib/buffers.ts#L23) | `currentFile`, `findFileBuffer`, `killCurrentBuffer`, `bufferNames` |
| Per-window positions | [`src/lib/project-view.ts`](../../src/lib/project-view.ts) | `placeCursor`, `currentPlace` |
| Revision-aware reads | [`src-tauri/src/revision.rs:15`](../../src-tauri/src/revision.rs#L15) | `ProjectSource`, `tree`, `read_file`, `list_tree_dir`, `tree_files` |

## Code

Find-file: the open buffer, else the adopted preview, else a new one being read
([`src/lib/project.ts:282`](../../src/lib/project.ts#L282)):

```ts
function bufferFor(path: string, choice: SourceChoice): FileBufferId {
  const open = findFileBuffer(choice.source, path);
  if (open) return open.id;
  const preview = previewOf(choice.source, path);
  if (preview) {
    useFilesStore.getState().adopt(preview.id);
    return preview.id;
  }
  const buffer: FileBuffer = {
    id: newFileBufferId(),
    path,
    source: choice.source,
    sourceLabel: choice.label,
    content: null,
  };
  useFilesStore.getState().add(buffer);
  void readInto(buffer);
  return buffer.id;
}
```

Keeping open files in step with a new comparison
([`src/lib/project.ts:461`](../../src/lib/project.ts#L461)):

```ts
for (const buffer of useFilesStore.getState().buffers) {
  let choice = now.find((c) => sameSource(c.source, buffer.source));
  if (!choice && before) {
    const was = before.findIndex((c) => sameSource(c.source, buffer.source));
    if (was >= 0) choice = now[was];
  }
  if (!choice) {
    kill.push(buffer.id);
    continue;
  }
  // … re-point a moved buffer in place, re-read working-tree ones
}
killFileBuffers(kill);
```

## Decisions

- **Never silently show the checkout.** Opening a file from a `master...feature` diff must
  show that branch's content, even when another branch is checked out. Everything that
  reads repository content takes a `ProjectSource` for this reason.
- **Read-only.** This is a review tool, not an editor.
- **Files as buffers, revisions in the identity.** Emacs's model: opening never replaces,
  and the same path at two revisions (old and new side) is two buffers you can put side by
  side.
- **Kill what a review left behind.** A file from a comparison no longer on screen would
  show a revision nothing is about; re-pointing a moved branch's files keeps windows in
  place instead of closing them.
- **The tree is the project buffer's.** The diff and log are full-frame buffers, as in
  magit; the tree would only take room there.

## Tests

- `tests/loading.ts`: a moved branch refresh re-points open buffers; buffers outside a new
  comparison are killed while its old and new sides survive; file reads can't replace a
  buffer re-pointed to another revision; read failures render an explanation.
- `tests/navigation.ts`: the diff takes the frame and returning restores layout, selection
  and tree focus; a killed file doesn't reappear when the layout is restored; no file open
  stays in the main window; `M-x project` ends in the project buffer even when the frame
  was taken beside a file.
- `tests/algorithms.ts`: `revision selection uses target, merge base, first parent, and HEAD as appropriate`.
- `src-tauri/src/revision.rs`: `reads_file_content_from_the_named_revision`,
  `tree_reads_ignore_a_dirty_working_tree`, `worktree_reads_reject_paths_outside_the_repository`,
  `worktree_reads_allow_internal_symlinks_and_reject_external_ones`,
  `invalid_utf8_is_an_error_for_both_worktree_and_committed_reads`,
  `invalid_or_unknown_commits_do_not_fall_back_to_the_worktree`.
- `src-tauri/src/commands_tests.rs`: `file_read_commands_respect_the_requested_revision_from_a_nested_repo_path`.

## The pages of this part

| Page | Feature |
| --- | --- |
| [file-tree.md](file-tree.md) | changed vs all files, folder chains, previews, follow mode, `] u` |
| [file-viewer.md](file-viewer.md) | CodeMirror and Vim, change marks, deleted lines, the overview ruler, occurrences |
| [markdown.md](markdown.md) | Markdown rendered in place, following links |
| [images.md](images.md) | pictures, before and after, SVG source |
| [jsdoc.md](jsdoc.md) | JSDoc highlighting and navigation |

## See also

- [Comparisons](../1-reviewing/comparisons.md): what decides the revision.
- [Windows and buffers](../3-navigation/windows-and-buffers.md): splits, `C-x b`, the stash.
