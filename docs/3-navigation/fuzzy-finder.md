# The file finder

> `C-x C-f` finds any file of the revision under review by a few letters of its path. The
> files the comparison changed come first, under their own heading, and every other file
> after them, so a file the change didn't touch is still one search away.

## What happens

- **`C-x C-f`** (`M-x find`) opens the finder docked at the bottom: type to narrow, `↑`/`↓`
  or `C-n`/`C-p` to move, `RET` to open the file as a buffer. **`C-x 4 C-f`** opens it in
  the [other window](windows-and-buffers.md) instead.
- **Fuzzy, by path.** The letters match anywhere in the path, in order, and the matched
  characters are highlighted. Case is ignored until you type a capital. The file name
  comes first in each row, the folders after it.
- **Changed files first.** While the [tree](../2-project/file-tree.md) lists changed files
  (`C-x v c`, the default), the finder groups its results under `changed` and
  `unchanged`. A changed file opens where the tree would open it: a deletion on the old
  side, the only revision that still has it.
- **The revision under review.** It lists the files of the revision the project buffer
  reads: the branch's tip or the commit, not the checkout. In the working tree, that is
  every tracked file plus untracked files git doesn't ignore.
- An empty query lists the first files by path, so the finder shows something at once.
  Each opening starts empty.

## How it works

1. **`FuzzyFinderHost`** renders a `NeoPicker` while `useUIStore.picker` is `fuzzyFiles`.
   It reads `useProjectStore.source` (the revision) and, when the filter is `changed`, the
   comparison's paths.
2. **Two queries, 70 ms after typing stops.** `fuzzy_files` is asked once with `only` set
   to the changed paths and once over every file (with room for the changed ones to be
   taken out), and the rows are the changed matches followed by the rest, up to 60.
3. **Ranking.** `fuzzy::fuzzy_files` ranks with nucleo's matcher in path mode, smart case
   and normalization, returning each match's character indices for highlighting.
4. **Listing.** `repo_files` lists a commit's tree (`revision::tree_files`), or for the
   working tree the index plus untracked, not ignored, files that still exist on disk.
5. **Opening.** A changed file goes through `openFileFromDiff` with its side; any other
   through `openFileInProject`. Both record a jump.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The finder | [`src/components/FuzzyFinderHost.tsx:33`](../../src/components/FuzzyFinderHost.tsx#L33) | `FuzzyFinderHost`, `LIMIT` |
| The picker | [`src/components/NeoPicker.tsx:73`](../../src/components/NeoPicker.tsx#L73) | `NeoPicker`, `group` |
| Ranking | [`src-tauri/src/fuzzy.rs:60`](../../src-tauri/src/fuzzy.rs#L60) | `fuzzy_files`, `FileMatch` |
| Which files | [`src-tauri/src/fuzzy.rs:24`](../../src-tauri/src/fuzzy.rs#L24) | `repo_files` |
| The command | [`src-tauri/src/commands.rs:435`](../../src-tauri/src/commands.rs#L435) | `fuzzy_files` |

## Code

Changed files first, then the rest
([`src/components/FuzzyFinderHost.tsx:65`](../../src/components/FuzzyFinderHost.tsx#L65)):

```ts
void Promise.all([
  only ? fuzzyFiles(repoPath, source, query, LIMIT, only) : [],
  fuzzyFiles(repoPath, source, query, LIMIT + (only?.length ?? 0), null),
]).then(([changed, all]) => {
  if (cancelled) return;
  const rest = only ? all.filter((m) => !changedByPath.has(m.path)) : all;
  setRows([...changed, ...rest.slice(0, LIMIT)]);
});
```

## Decisions

- **Don't narrow, order.** The tree narrows to the change; the finder can't, because the
  file you need to check (the caller, the config) is often one the change didn't touch.
- **The reviewed revision.** A file found from a branch review must be the branch's
  version, not whatever is checked out.
- **Ranking in Rust.** nucleo is fast over tens of thousands of paths and keeps the
  webview free.

## Tests

- `src-tauri/src/fuzzy.rs`: `ranks_tracked_and_untracked_skips_ignored`,
  `ranks_only_the_given_paths`, `revision_source_lists_that_commits_files_only`.

## To change

- **How many rows:** `LIMIT` in `FuzzyFinderHost.tsx`.
- **The debounce:** the 70 ms timeout in `FuzzyFinderHost.tsx`.

## See also

- [Repository search](repository-search.md): search by content instead of by name.
- [Picker previews](picker-previews.md): the finder doesn't preview yet.
