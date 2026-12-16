# The file viewer

> A read-only CodeMirror editor with Vim keys and syntax highlighting, showing the whole
> file with the comparison's changes marked on it: gutter signs, tinted lines, the lines
> that were taken out, and a ruler beside the scrollbar that shows where they all are.

## What happens

- **Vim to read.** Every Vim motion, search and visual selection works; the arrows,
  `Home`/`End` and `PageUp`/`PageDown` go to Vim too. Nothing can be typed: the viewer is
  read-only. `C-f` is Vim's page down, not a find panel; search is
  [`C-s`](../3-navigation/search.md).
- **Syntax highlighting** loads lazily by extension, for every language CodeMirror's
  `language-data` knows, plus Svelte, Astro and GitHub-flavoured Markdown (tables, task
  lists, strikethrough, fenced code highlighted in its own language).
- **The comparison's changes are marked**, while the buffer reads the comparison's new
  side:
  - git signs in the gutter, as an editor draws them: a green bar beside added lines, a
    blue one beside modified lines, a red notch between the lines where something was
    taken out (the header adds the file's `+adds −dels`);
  - a tint on those lines;
  - **the removed lines themselves**, shown as a block above where they went, while
    `C-x v c` (`M-x changed`) is on, the default. Turn it off to read the file as it is now;
  - word emphasis on what changed within a line, following `C-x v w` (`M-x diffmode`),
    as in the [diff buffer](../1-reviewing/diff-buffer.md).
- **A deleted file** opens at the old side, every line tinted and signed as removed.
- **A file read at the old side of a modification** (the merge base, `HEAD`) shows no
  marks: they describe the new side.
- **Flagged lines are tinted** too, on the side the buffer reads.
- **The overview ruler**, a strip beside the scrollbar, maps the whole file: each change
  in its gutter sign's colour, flags in amber, the part on screen as a band and the cursor
  as a line, so a change out of sight still shows. Click a mark to go to that change, or
  anywhere else on the strip to go to that part of the file. It shows only while there is
  something to mark.
- **Occurrences.** When the cursor rests on a symbol, its other occurrences in the file
  light up. In Java, JavaScript and TypeScript, the [cross-reference](../3-navigation/cross-references.md)
  index decides, so a field and a same-named local stay apart; elsewhere it matches by
  name, skipping keywords, comments and literals.
- **The mode line** says `change 2/5` when the cursor is on a change, else how many there
  are.

| Key | Action |
| --- | --- |
| `] c` / `[ c` | Next / previous change in the file (Vim count: `3]c`) |
| `] f` / `[ f` | Next / previous changed file, at its first change |
| `] u` / `[ u` | Next / previous file still to review, at what's left in it (wraps) |
| `;` / `,` | Repeat the last `]` / `[` jump forward / backward (or Vim's `f` / `t` search) |
| `r` | Mark this file reviewed |
| `!` | Flag the selected lines, or the cursor's |
| `u` | Unmark the selected lines, else the whole file (asks before deleting a note) |
| `x` | [Resolve](../1-reviewing/resolving-flags.md) the flags on the selected lines, else the whole file's (asks first) |
| `M-.` / `M-?` | [Definition / references](../3-navigation/cross-references.md) (Ctrl+click: definition) |
| `C-c C-o` | Follow the [Markdown](markdown.md) link at the cursor |
| `C-c C-c` | An SVG: the [picture](images.md) or its source |
| `M-g g` | Go to line |
| `C-s` | Swiper over the file and its removed lines |
| `n` / `N` | Next / previous match of the last search |
| `y` | [Yank](../3-navigation/yanking.md) to the clipboard (`yy`, `y` + motion, visual `y`) |
| `q` | Back to the diff (a window split off beside it closes) |

## How it works

1. **The editor.** `FileView` renders one CodeMirror view per window and buffer, so one
   file can be in two windows with two cursors. Its extensions are Vim, the viewer keymap,
   the change marks, flag tints, the ruler, occurrences, Swiper's highlights, JSDoc, and
   `EditorState.readOnly`; Markdown adds its rendered view.
2. **Which change.** `changeForFile` returns the comparison's `ChangedFile` only when the
   buffer's revision is `ambientSource` (the new side); `deletionForFile` only when a
   deleted file is read at `baseSource`.
3. **Change blocks.** `changeBlocks` splits each hunk into blocks, one per maximal run of
   removed and added lines: `modified` lines (replacing a removed one), `added` lines,
   the `removed` lines with word segments, and `removedAt`, the line they sat above. It is
   cached per `ChangedFile`.
4. **Marks.** `FileView` dispatches `setDiffMarks` with each block plus `showRemoved`
   (`filter === "changed"`) and `words` (`diffHighlight === "word"`). `diff-marks.ts`
   keeps them in a **state field**, because CodeMirror rejects block widgets from a view
   plugin: line classes, gutter signs and a `RemovedLines` widget per block.
5. **Navigation.** `gotoChange` moves to the next block start after the cursor;
   `gotoChangedFile` walks `changedFileOrder` (the changed tree's order), opening each at
   `firstChange`, images included, other binary files skipped. `] u` is
   [`gotoFileToReview`](file-tree.md).
6. **Vim-native keys.** `] c`, `] f`, `] u`, `;`, `,`, `r`, `!`, `u`, `x` and `q` are
   mapped as Vim commands (`vim-nav.ts`), not CodeMirror keys, so a sequence Vim also uses
   (`]]`, `[(`) still reaches Vim whole, and Vim's count applies. `;` and `,` repeat the
   last `]` / `[` motion (`bracket-repeat.ts`) across `j`/`k` and file switches, and hand
   control back to Vim's `f` / `F` / `t` / `T` character search as soon as one runs in the
   viewer (modal editors, visual mode and operator-pending motions stay pure Vim).
7. **The ruler** (`overview-ruler.ts`) reads `markedBlocks` and `flaggedLines` and places
   them through CodeMirror's height map, so wrapped lines and removed-line widgets are
   counted.
8. **Occurrences** (`occurrences.ts`) wait 120 ms after a move, ask `xref::occurrences`
   (which never waits for the index lock and answers `None` when it can't), and fall back
   to name matching; an answer for a place already left is dropped.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The viewer | [`src/components/FileView.tsx:100`](../../src/components/FileView.tsx#L100) | `FileView`, `BASIC_SETUP`, `trackPosition` |
| Which change a buffer shows | [`src/lib/project-diff.ts:107`](../../src/lib/project-diff.ts#L107) | `changeForFile`, `deletionForFile` |
| Change blocks | [`src/lib/project-diff.ts:17`](../../src/lib/project-diff.ts#L17) | `ChangeBlock`, `changeBlocks`, `blockStart`, `firstChange` |
| `] c` and `] f` | [`src/lib/project-diff.ts:192`](../../src/lib/project-diff.ts#L192) | `gotoChange`, `gotoChangedFile` |
| `;` / `,` bracket repeat | [`src/lib/bracket-repeat.ts:1`](../../src/lib/bracket-repeat.ts#L1) | `rememberProjectBracket`, `lastViewerBracket`, `hookVimCharSearch` |
| Marks and removed lines | [`src/editor/diff-marks.ts:119`](../../src/editor/diff-marks.ts#L119) | `buildMarks`, `setDiffMarks`, `setDeletedFile`, `markedBlocks`, `shownChangeLines` |
| Flag tints | [`src/editor/flag-decorations.ts:9`](../../src/editor/flag-decorations.ts#L9) | `flagDecorations`, `setFlagLines`, `flaggedLines` |
| The ruler | [`src/editor/overview-ruler.ts:211`](../../src/editor/overview-ruler.ts#L211) | `overviewRuler` |
| Occurrences | [`src/editor/occurrences.ts:129`](../../src/editor/occurrences.ts#L129) | `occurrenceHighlight`, `REST_MS` |
| Occurrences from the index | [`src-tauri/src/xref/mod.rs:195`](../../src-tauri/src/xref/mod.rs#L195) | `occurrences` |
| Viewer keys | [`src/editor/viewer-keymap.ts:51`](../../src/editor/viewer-keymap.ts#L51) | `VIEWER_HANDLERS`, `viewerKeymap` |
| Vim-mapped keys | [`src/editor/vim-nav.ts:18`](../../src/editor/vim-nav.ts#L18) | `defineNavVim` |
| Languages | [`src/editor/languages.ts:37`](../../src/editor/languages.ts#L37) | `languages` |
| The change count | [`src/components/BufferStatusBar.tsx:148`](../../src/components/BufferStatusBar.tsx#L148) | the `status-change` segment |

## Code

Change marks only describe the new side
([`src/lib/project-diff.ts:107`](../../src/lib/project-diff.ts#L107)):

```ts
export function changeForFile(
  diff: DiffSummary | null,
  source: ProjectSource,
  path: string | null,
): ChangedFile | null {
  if (!diff || !path) return null;
  if (!sameSource(source, ambientSource(diff.comparison).source)) return null;
  const file = diff.files.find((f) => f.path === path);
  return file && file.status !== "deleted" && !file.binary ? file : null;
}
```

Removed lines follow `changed`, word emphasis follows the diff mode
([`src/components/FileView.tsx:195`](../../src/components/FileView.tsx#L195)):

```ts
useEffect(() => {
  if (!view) return;
  const shown = blocks.map((b) => ({
    ...b,
    showRemoved: changedOnly,
    words: diffHighlight === "word",
  }));
  view.dispatch({ effects: setDiffMarks.of(shown) });
}, [blocks, changedOnly, content, diffHighlight, view]);
```

## Decisions

- **The whole file, with the change on it.** The diff shows what changed; the viewer shows
  it where it lives, so a reviewer reads the change with everything around it.
- **Removed lines as widgets, not text.** The document stays the file's text, so line
  numbers, Vim motions, flags and saved positions mean the same lines with or without
  them.
- **Marks only on the side they describe.** A file read at the merge base would otherwise
  show marks on lines they don't describe.
- **Read-only, Vim to read.** Reviewers move through code; editing belongs to the agent
  and the editor.
- **One `changed` switch.** The changed-files tree and inline removed lines are one mode:
  you are either reviewing the change or reading the revision.
- **Occurrences by the index where it can answer.** Matching by name would light a field
  and a local of the same name together.

## Tests

- `tests/algorithms.ts`: change blocks pair replacements and preserve extra additions;
  extra removed lines stay reachable; context separates blocks; change marks only describe
  the matching revision and deletions only the old side.
- `tests/review.tsx`: `RET on a file or hunk row opens the file at its first change, not the context above it`.
- `tests/previews.tsx`: a file opened from the diff while still being read shows its first
  change; reading an open file again keeps the reader's line on screen.
- `tests/jsdoc.ts`: flags, word diffs, Swiper and Vim navigation coexist with documentation marks.
- `tests/keyboard.ts`: viewer `;` / `,` repeat `] c` / `] u` across `j` / `k` and file
  switches, hand back to Vim's `f` / `t` (including `f:`), and stay isolated from modal
  editors.
- `tests/images.tsx`: `;` repeats `] f` from an image view.
- `src-tauri/src/xref/java.rs`: `occurrences_keep_the_field_apart_from_a_same_named_local`,
  `occurrences_count_columns_in_utf16`, `occurrences_answer_only_for_what_is_indexed`;
  `src-tauri/src/xref/js/tests.rs`: `occurrences_keep_a_field_apart_from_a_same_named_local`.

## To change

- **A new viewer key:** add it to `VIEWER_KEYS` in `lib/keymap.ts` and its handler to
  `VIEWER_HANDLERS`; mark it `vim: true` if it is a sequence Vim must see whole or should
  take a count (see [keys and commands](../3-navigation/keys-and-commands.md)).
- **A new language:** add a `LanguageDescription` to `extra` in `editor/languages.ts`.
- **The occurrence delay:** `REST_MS` in `editor/occurrences.ts`.

## See also

- [The file tree](file-tree.md): `C-x v c`, `] u` from the tree.
- [Marks](../1-reviewing/marks.md): what `r`, `!` and `u` do in the viewer.
- [Markdown](markdown.md), [images](images.md), [JSDoc](jsdoc.md): what the viewer does
  for those files.
- [Search](../3-navigation/search.md): Swiper over the removed lines too.
