# The file tree

> The left side of the project buffer. It starts by listing only the files the comparison
> changed, compacts single-folder chains into one row, previews a file as the cursor
> rests on it, and follows whatever file the selected window shows.

## What happens

- **Changed files first.** The tree initially lists only the files the comparison on
  screen changed: the commit's files, every file the branch touched, or the uncommitted
  ones. Each carries its status letter and `✓` (fully reviewed or ignored) or `⚑`
  (flagged). **`C-x v c`** (`M-x changed`) toggles to all files of the revision, and the
  echo area says `Changed: off — all files, deleted lines hidden`. The choice is a
  standing preference: it stays across comparisons, so it keeps following what is under
  review. The same toggle hides or shows deleted lines in the
  [viewer](file-viewer.md).
- **Folder chains are one row.** A folder holding nothing but one other folder shares its
  row with it, so a Java package reads `java/com/example/library` instead of four rows.
- **Both views share their folds.** A folder open among all files is open among changed
  ones too, and folds survive comparisons and revisions.
- **The tree previews; it doesn't open.** Moving the cursor onto a file (after a 60 ms
  rest, so holding `j` reads nothing) or clicking it shows the file in the window where it
  would open, while the tree keeps the keyboard. The preview leaves no trace in `C-x b`,
  window history or the buffer list. `RET`, a double-click, or moving into that window
  (a click in the file, `C-x o`, `C-w l`, `C-x 1`) opens it for real.
- **The cursor follows the file on screen**, as treemacs's follow mode does: open a file,
  jump to a definition, `C-x o` to another window, and the tree's cursor moves to that
  file, opening its folders (in the changed view, only for a file it lists).
- **`C-x C-j`** (`M-x reveal`, Emacs's `dired-jump`) puts the cursor on the current file
  and gives the tree the keyboard. From the diff, it takes the file under the diff's
  cursor and enters project mode, previewing it. A file the changed view doesn't list
  switches the tree to all files.
- **The tree has the keyboard only while it is on screen**, which is project mode. `C-x 0`
  from the tree closes the window it opens files in; when that ends project mode, the
  keyboard goes to the window that remains. See
  [windows and buffers](../3-navigation/windows-and-buffers.md).
- **`] u` / `[ u`** go to the next or previous file with something still to review, at its
  first unit still to review, previewing it. They walk the changed-files order from the
  cursor and wrap; the echo area says `src/Order.java — 3 files left to review`.
- **Resizing.** Drag the tree's edge, or `C-x {` / `C-x }` (then `{` `}` alone keep
  adjusting); the width is remembered and clamped so the windows keep 320px.
  `C-x t t` (`M-x toggle-tree`) hides the tree until `C-x o` or `C-x t t` brings it back.
- Working-tree listings skip `.git` and git-ignored paths, so the tree mirrors what is
  under version control.

| Key | Action |
| --- | --- |
| `j` / `k` | Next / previous row (a file shows as a preview) |
| `g g` / `G` | First / last row |
| `RET`, `l`, `<right>` | Open the file, or open the folder |
| `o` | Open the file in the other window |
| `h`, `<left>` | Close the folder, or go to its parent |
| `TAB` | Fold or unfold the folder |
| `] u` / `[ u` | Next / previous file still to review |
| `;` / `,` | Repeat the last `]` / `[` jump forward / backward |
| `r` · `f` · `i` · `u` | Review · flag · ignore · unmark the file ([marks](../1-reviewing/marks.md)) |
| `x` | [Resolve](../1-reviewing/resolving-flags.md) the file's flags (asks first) |
| `n` / `N` | Next / previous [search](../3-navigation/search.md) match in the tree |
| `C-x o` | To the viewer (or the next window) |
| `C-x {` / `C-x }` | Narrower / wider |
| `C-x t t` | Hide or show the tree |
| `q` | Back to the diff |

## How it works

1. **Two views, one fold state.** `useProjectStore.filter` is `changed` or `all`.
   `expanded` is the set of open folders for both; `openFolders` also opens every folder
   above a path, because the two views group chains differently (`java/com/acme` is one
   row in one and three in the other). Only `reset` (closing or opening a repository)
   clears it.
2. **The changed view is synthesized.** `buildChanged` builds a tree from the comparison's
   own paths, never from disk: folders first, case-insensitive, chains compacted. Its
   folders open as they first appear in a comparison, then fold like any other.
   `changedFileOrder` is that order, which `] f` and `] u` walk.
3. **The full view is listed lazily.** `list_repo_dir` (`tree::list_dir`) lists one folder
   at the project's revision, ignore-aware in the working tree, and compacts chains: a
   compacted entry's `path` is the deepest folder, which is what expanding it lists.
4. **The cursor is a path** (`treeCursor`), so rows arriving or folding around it don't
   move it; while its row isn't shown, it sits on the nearest folder above.
5. **Previews.** `previewFile` reads the file into `useFilesStore.preview`, a buffer
   outside the buffer list, and sets `useWindowStore.preview` (`{win, key, under}`): the
   window renders the preview over what it shows without changing it. A read that finishes
   after a newer preview, a repository change or a revision change is dropped. `RET`
   adopts the preview (same id, so the editor isn't remounted); focus landing in its
   window calls `openPreview`, which records a jump.
6. **Following.** A `useWindowStore` subscription in `lib/project.ts` watches the selected
   window's file and calls `revealInTree` while the tree doesn't have the keyboard.
7. **Reviewing.** `r`, `f`, `i`, `u` call `reviewFile`, `flagFile`, `ignoreFile` and
   `unmarkFile` in `project-review.ts`, which act on the whole file in the comparison on
   screen.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The tree | [`src/components/ProjectTree.tsx:100`](../../src/components/ProjectTree.tsx#L100) | `ProjectTree`, `buildVisible`, `PREVIEW_DELAY_MS` |
| Key handlers | [`src/components/ProjectTree.tsx:336`](../../src/components/ProjectTree.tsx#L336) | `handlers` |
| Tree state | [`src/state/project.ts:47`](../../src/state/project.ts#L47) | `expanded`, `treeCursor`, `filter`, `treeWidth`, `treeHidden`, `openFolders` |
| The changed view | [`src/lib/changed-tree.ts:19`](../../src/lib/changed-tree.ts#L19) | `buildChanged`, `changedFileOrder` |
| Listing a folder | [`src-tauri/src/tree.rs:102`](../../src-tauri/src/tree.rs#L102) | `list_dir`, `TreeEntry` |
| Toggling and revealing | [`src/lib/project.ts:188`](../../src/lib/project.ts#L188) | `revealInTree`, `toggleChangedOnly`, `revealFile` |
| Previews | [`src/lib/project.ts:375`](../../src/lib/project.ts#L375) | `previewFile`, `openPreview` |
| Following the selected window | [`src/lib/project.ts:352`](../../src/lib/project.ts#L352) | the `useWindowStore.subscribe` follow mode |
| Width and hiding | [`src/lib/project.ts:118`](../../src/lib/project.ts#L118) | `resizeTree`, `toggleTree`, `TREE_STEP_PX`, `VIEWER_MIN_PX` |
| `] u` / `[ u` | [`src/lib/project-review.ts:150`](../../src/lib/project-review.ts#L150) | `gotoFileToReview`, `filesToReview` |
| `;` / `,` repeat | [`src/lib/bracket-repeat.ts:1`](../../src/lib/bracket-repeat.ts#L1) | `lastTreeBracket` |

## Code

Compacting a folder chain in the changed view
([`src/lib/changed-tree.ts:19`](../../src/lib/changed-tree.ts#L19)):

```ts
for (const [dirName, first] of [...dir.dirs].sort(([a], [b]) => byName(a, b))) {
  // A folder holding just one folder is one row (`java/com/acme`), as the full
  // listing compacts it (`tree::list_dir`).
  let child = first;
  let label = dirName;
  let path = prefix ? `${prefix}/${dirName}` : dirName;
  while (child.files.length === 0 && child.dirs.size === 1) {
    const [[innerName, inner]] = [...child.dirs];
    label = `${label}/${innerName}`;
    path = `${path}/${innerName}`;
    child = inner;
  }
  out.push({ entry: { name: label, path, isDir: true }, depth });
  if (isOpen(path)) walk(child, path, depth + 1);
}
```

Follow mode ([`src/lib/project.ts:352`](../../src/lib/project.ts#L352)):

```ts
useWindowStore.subscribe((ws) => {
  if (ws.treeFocused) {
    followed = undefined;
    return;
  }
  const key = onScreen(ws, ws.selected);
  if (key === followed) return;
  followed = key;
  if (!key || !isFileKey(key)) return;
  const path = bufferOnScreen(useFilesStore.getState(), key)?.path;
  if (path && (useProjectStore.getState().filter === "all" || changeAt(path))) {
    revealInTree(path);
  }
});
```

## Decisions

- **Changed files by default.** In a review, the files that matter are the ones the change
  touched; the [fuzzy finder](../3-navigation/fuzzy-finder.md) still finds any other.
- **Synthesize, don't list, the changed view.** The comparison already has every path it
  needs, at the right revision, so there's nothing to read from disk.
- **Preview without opening.** Walking the tree shouldn't fill `C-x b` and the window
  history with every file passed on the way.
- **A rest before reading.** Holding `j` through a long folder would otherwise read every
  file.
- **Compact chains.** Deep package folders (Java, Kotlin) would otherwise cost a row and a
  keypress per level.

## Tests

- `tests/algorithms.ts`: changed-file trees compact folder chains and expand by their
  deepest path; changed-file navigation follows folder-first, case-insensitive order.
- `tests/loading.ts`: a newer preview wins when reads finish out of order; previews
  finishing after a repository or revision change can't appear; opening a preview adopts
  its buffer without re-reading.
- `tests/navigation.ts`: tree previews never enter buffer history and disappear when
  another window is selected; window cycling includes the tree; the tree lets go of the
  keyboard when project mode ends under it and takes it only while on screen; `C-x C-j`
  reveals the file even when the frame was taken beside it.
- `tests/keyboard.ts`: `;` / `,` repeat `] u` in the tree and keep its repeat after a
  viewer `] c`.
- `tests/focus.tsx`: the tree takes the keyboard back after an `M-x` command with nothing
  to do; `C-x 0` from the tree leaves the keyboard with the window that remains.
- `src-tauri/src/tree.rs`: `compacts_single_folder_chains`, `compacts_a_committed_tree_too`,
  `an_ignored_sibling_does_not_break_a_chain`.

## To change

- **Preview delay:** `PREVIEW_DELAY_MS` in `ProjectTree.tsx`.
- **Resize step and minimum viewer width:** `TREE_STEP_PX` and `VIEWER_MIN_PX` in
  `lib/project.ts` (and `WINDOWS_MIN_WIDTH` in `ProjectTree.tsx`).
- **Status glyphs:** `STATUS_GLYPH` in `ProjectTree.tsx`.

## See also

- [The file viewer](file-viewer.md): where the tree opens and previews files.
- [Marks](../1-reviewing/marks.md): whole-file review from the tree.
- [Windows and buffers](../3-navigation/windows-and-buffers.md): `C-x o` and the tree.
