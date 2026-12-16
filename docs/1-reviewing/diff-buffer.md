# The diff buffer

> The comparison on screen as a magit-style list of files, hunks and lines, grouped into
> what is left to review, what is flagged, what is done and what was set aside. You move
> with Vim keys, fold with `TAB`, and mark as you go.

## What happens

- The list has up to four **sections**, always in this order: **To review**,
  **Flagged**, **Reviewed**, **Ignored**. An empty section is hidden. Each header counts
  its units (hunks, or whole files for binary ones). A file whose hunks are in different
  sections appears once in each.
- **Files start folded.** `TAB` unfolds a file, folds a hunk, folds a whole section, or,
  on a commit's message, folds it down to the subject line.
- A file row shows its status (`A`, `M`, `D`, `R`), its path with the folders dimmed
  (a rename reads `src/{model/Item.java → catalog/CatalogItem.java}`), `+adds −dels`, a
  green `●` when it has staged changes (working tree only: committed history has no
  staging), `generated` for a [generated file](generated-files.md), and `✓` or `⚑` for
  its marks.
- **Edited lines highlight only what changed.** Each removed line is paired with the added
  line that replaced it and the changed words are emphasised. `C-x v w`
  (`M-x diffmode`) switches between word and whole-line highlighting, here and in the
  [file viewer](../2-project/file-viewer.md).
- Long lines wrap instead of being cut, so a row can be several lines tall.
- In commit mode the first row is the commit itself: subject, author, date and body. A
  [note on the whole commit](notes.md) sits right under it.
- **Opening a file.** `RET` opens the file under the cursor in the
  [project buffer](../2-project/README.md), at that line; from a file or hunk row, at its
  first change. `o` opens it in the other window, and `C-o` shows it there while the diff
  keeps the keyboard, so you can go on down the hunks with the file beside them. The file
  opens at the revision the diff came from: the target (or the commit) for added and
  modified lines, the old side (`HEAD`, the merge base, the first parent) for a deletion.
- With nothing to show, the buffer is a small terminal that runs `git status` and says
  the tree is clean (or, for a branch pair, that there is nothing between the two).

| Key | Action |
| --- | --- |
| `j` / `k` | Next / previous row (a count works: `5j`) |
| `g g` / `G` | First / last row (or the counted row) |
| `] f` / `[ f` | Next / previous file (a count works) |
| `] h` / `[ h` | Next / previous hunk (a count works) |
| `] s` / `[ s` | Next / previous section (a count works) |
| `;` / `,` | Repeat the last `]` / `[` jump forward / backward (a count works) |
| `^` | Enclosing file or section (`magit-section-up`; `^ r` reviews the whole file) |
| `TAB` | Fold or unfold the section, file, hunk, or commit message |
| `RET` | Open the file at this line, as a buffer |
| `o` | The same, in the other window |
| `C-o` | Show it in the other window, staying in the diff |
| `v` / `V` | Start or end a line selection |
| `r` · `f` · `i` · `u` | Reviewed · flag · ignore · unmark ([marks](marks.md)) |
| `x` | Resolve flags ([resolving flags](resolving-flags.md)) |
| `y y`, `y` + motion, visual `y` | Yank source lines ([yanking](../3-navigation/yanking.md)) |
| `C-s` · `n` / `N` | [Search](../3-navigation/search.md) the diff, folded files too |
| `C-e` / `C-r` | Scroll one line down / up |
| `q` | Back to the commits buffer (reviewing a commit or a range) |
| `ESC` / `C-g` | End the selection |

## How it works

1. **Rows.** `buildRows` flattens the diff into a `Row[]` of kinds `commit`,
   `commitNote`, `section`, `file`, `hunk`, `line` and `note`. It first buckets every
   hunk (or a binary file as a whole) into a section with `sectionForHunk` /
   `sectionForFile` from [`coverage.ts`](marks.md), then emits the sections in
   `SECTION_ORDER`, skipping folded parts.
2. **A custom list, not CodeMirror.** The buffer is an HTML list driven by its own
   `onKeyDown`. Rows are virtualised: only those within `VIRTUAL_OVERSCAN` pixels of the
   viewport are mounted, using estimated heights (`estimatedRowHeight`) until each row is
   measured. Because a row can wrap, a visual line is measured from the list's
   `line-height`, which is what `C-e` / `C-r` scroll by.
3. **Keys.** `onKeyDown` calls `dispatchKey("diff", e, KEYMAP.diff, handlers)`. The
   `handlers` map is typed `Record<DiffAction, KeyHandler>`, so an action in
   [the keymap](../3-navigation/keys-and-commands.md) with no handler fails the build.
   Counts (`5j`, `3yy`) come through `vimSequence(keys).count`.
4. **Folds** live in `useRepoStore` (`expandedFiles`, `collapsedHunks`,
   `collapsedSections`). They are reset when the comparison's identity changes
   (`comparisonEpoch`), and kept on a refresh of the same comparison. The commit message
   fold (`messageFolded`) is the buffer's own state, so it carries over to the next
   commit.
5. **Word diff.** `refineHunk` pairs each run of removed lines with the run of added lines
   after it, line by line, and diffs each pair by tokens with an LCS (`wordDiff`). Lines
   left over on either side are wholly new or old. Lines over 800 tokens are treated as
   wholly changed. Results are cached per hunk.
6. **Opening.** `openAtCursor` finds the side and line under the cursor (`firstChange` /
   `hunkFirstChange` for file and hunk rows) and calls `openFileFromDiff`, which opens the
   old side's revision (`baseSource`) for a deletion.
7. **Staying mounted.** The buffer is rendered once and moved between windows, so its
   cursor, folds and scroll survive any switch (see
   [windows and buffers](../3-navigation/windows-and-buffers.md)).

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The buffer | [`src/components/DiffBuffer.tsx:470`](../../src/components/DiffBuffer.tsx#L470) | `DiffBuffer` |
| Row model | [`src/components/DiffBuffer.tsx:72`](../../src/components/DiffBuffer.tsx#L72) | `Row`, `rowFile`, `SECTION_ORDER`, `SECTION_LABEL` |
| Flattening | [`src/components/DiffBuffer.tsx:342`](../../src/components/DiffBuffer.tsx#L342) | `buildRows`, `placeNotes` |
| Virtualisation | [`src/components/DiffBuffer.tsx:130`](../../src/components/DiffBuffer.tsx#L130) | `VIRTUAL_OVERSCAN`, `estimatedRowHeight`, `rowAtOffset` |
| Key handlers | [`src/components/DiffBuffer.tsx:1359`](../../src/components/DiffBuffer.tsx#L1359) | `handlers`, `onKeyDown`, `jumpBracket`, `parentRow`, `jumpParent` |
| Bracket jump repeat | [`src/lib/bracket-repeat.ts:1`](../../src/lib/bracket-repeat.ts#L1) | `rememberDiffBracket`, `lastDiffBracket` |
| Opening a file | [`src/components/DiffBuffer.tsx:1176`](../../src/components/DiffBuffer.tsx#L1176) | `openAtCursor` |
| First change of a file or hunk | [`src/lib/project-diff.ts:153`](../../src/lib/project-diff.ts#L153) | `firstChange`, `hunkFirstChange` |
| Opening at the right revision | [`src/lib/project.ts:438`](../../src/lib/project.ts#L438) | `openFileFromDiff` |
| Folds | [`src/state/repo.ts:13`](../../src/state/repo.ts#L13) | `Folds`, `setFolds` |
| Word diff | [`src/lib/word-diff.ts:99`](../../src/lib/word-diff.ts#L99) | `refineHunk`, `wordDiff`, `MAX_TOKENS` |
| Highlight mode | [`src/state/ui.ts:43`](../../src/state/ui.ts#L43) | `diffHighlight`, `toggleDiffHighlight` |
| The clean state | [`src/components/DiffCleanState.tsx:87`](../../src/components/DiffCleanState.tsx#L87) | `DiffCleanState` |
| The diff data | [`src/types/diff.ts:99`](../../src/types/diff.ts#L99) | `ChangedFile`, `Hunk`, `DiffLine` |

## Code

Bucketing hunks into sections, before any row is emitted
([`src/components/DiffBuffer.tsx:342`](../../src/components/DiffBuffer.tsx#L342)):

```ts
for (const file of files) {
  if (isFileUnit(file)) {
    // Binary / hunkless files are reviewed as a single file-scope unit.
    buckets[sectionForFile(reviewed, flags, ignored, file.path)].push({
      file,
      hunks: [],
    });
    continue;
  }
  // …
  for (const hunk of file.hunks) {
    // A hunk with no reviewable lines (neither added nor removed) → To review.
    const sec = hunkTarget(hunk)
      ? sectionForHunk(reviewed, flags, ignored, file.path, hunk)
      : "toReview";
    perSection[sec].push(hunk);
  }
  // …
}
```

Opening the file under the cursor: the side picks the revision
([`src/components/DiffBuffer.tsx:1176`](../../src/components/DiffBuffer.tsx#L1176)):

```ts
const openAtCursor = (options: ShowOptions = {}) => {
  const row = rows[cursor];
  const file = rowFile(row);
  if (!file) return;
  if (row.kind === "file") {
    const { side, line } = firstChange(file);
    openFileFromDiff(file.path, side, line, options);
    return;
  }
  const scope = cursorScope();
  const side = scope?.side === "old" ? "old" : "new";
  const first = row.kind === "hunk" && side === "new" ? hunkFirstChange(file, row.hunk) : null;
  openFileFromDiff(file.path, side, first ?? scope?.lo ?? 1, options);
};
```

Pairing removed and added runs for the word diff
([`src/lib/word-diff.ts:99`](../../src/lib/word-diff.ts#L99)):

```ts
let r = i;
while (r < lines.length && lines[r].kind === "removed") r++;
let a = r;
while (a < lines.length && lines[a].kind === "added") a++;
const pairs = Math.min(r - i, a - r);
for (let k = 0; k < pairs; k++) {
  const { removed, added } = wordDiff(lines[i + k].content, lines[r + k].content);
  out[i + k] = removed;
  out[r + k] = added;
}
```

## Decisions

- **Not CodeMirror.** The diff is a list of files, hunks and lines with marks and folds,
  as magit-status is, so it is a keyboard-driven HTML list. Only the
  [file viewer](../2-project/file-viewer.md) is an editor.
- **Sections by review state, not by staging.** magit groups by untracked, unstaged and
  staged. Here what matters is what's left to review, so that is on top.
- **Wrap, don't truncate.** A cut-off line could hide exactly the part that needs review.
  The cost is that rows have different heights, hence measured virtualisation.
- **Word diff is frontend only.** The backend emits line diffs; the frontend refines them,
  as git's diff-highlight and delta do. Very long lines (minified code) skip the LCS so
  they can't stall the UI.
- **Open at the first change, not the hunk's top.** A hunk starts with context lines;
  `RET` lands where `] c` would, on what changed.

## Tests

- `tests/algorithms.ts` (`npm run test:algorithms`): word diffs preserve both inputs for
  empty, whitespace, punctuation and Unicode edits, and highlight only replaced tokens.
- `tests/loading.ts`: refresh keeps folds; changing comparisons resets folds.
- `tests/keyboard.ts`, `tests/yank.tsx`, `tests/review.tsx`: counts, yanks, marking,
  `^` parent navigation and `;` / `,` bracket-jump repeats in the diff buffer.

## To change

- **Section order or labels:** `SECTION_ORDER` and `SECTION_LABEL` in `DiffBuffer.tsx`.
- **A new diff key:** add it to the `diff` scope in `lib/keymap.ts`, then a handler in
  `handlers`; the build fails until both exist.
- **Word-diff tokens:** `tokenize` in `word-diff.ts`; the cut-off is `MAX_TOKENS`.
- **Row heights before measuring:** `estimatedRowHeight`.

## See also

- [Marks](marks.md): what `r`, `f`, `i` and `u` do to a row.
- [Comparisons](comparisons.md): what the list is a diff of.
- [Search](../3-navigation/search.md): `C-s` over the whole diff.
