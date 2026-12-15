# Jump history

> `M-,` goes back to where you were and `C-M-,` forward again, like a browser, or Emacs's
> xref. It works across everything: a definition, a reference, a search result, a file
> from the finder, a row of the diff, a commit in the log.

## What happens

- **`M-,`** (`M-x back`) goes back, and **`C-M-,`** (`M-x forward`) goes forward again.
  Both keys work in every buffer. "Nowhere further back" means the history is empty.
- **What is recorded:** going to a definition (`M-.`, Ctrl+click, a candidate picked),
  a reference picked, a [repository search](repository-search.md) or
  [Swiper](search.md) result accepted, a file opened from the
  [finder](fuzzy-finder.md), the [tree](../2-project/file-tree.md) or `RET` in the diff,
  a [test ↔ code](test-and-code.md) jump, `M-g g`, a followed Markdown link, and buffer
  switches with `C-x b`, `C-x g` and `M-x diff`.
- **What isn't recorded:** small moves (`] c`, `j`, `n`), tree previews, a picker you
  dismissed, and `M-,` / `C-M-,` themselves.
- **A place** is a line and column in a file at a revision, a row of the diff (the file,
  and the line when the cursor was on one), or a commit in the log. Help is nowhere worth
  coming back to.
- **Back to the window it was in.** If the file you go back to is shown in another
  window, that window is selected with its cursor put back. After `C-x 4 .` from a test,
  `M-,` returns to the test's window instead of replacing the code beside it. A file
  killed since then is opened again.
- **A new move drops the way forward**, as in a browser.
- **A new comparison starts a fresh history**, and so does the comparison's revision
  moving under a refresh: rows and files of the old one mean nothing in the new one.
- At most 100 places are kept; the oldest fall off.

## How it works

1. **The store.** `useHistoryStore` holds `back` and `forward` lists of `Place`s.
   `record` pushes onto `back` (skipping a repeat of the top) and empties `forward`.
   `stepBack(here)` pops the last place that isn't `here` and pushes `here` onto
   `forward`. `stepForward` mirrors it.
2. **Where you are.** `currentPlace` reads the selected window: its file and cursor
   (falling back to the saved position while a tree preview covers the view), the diff's
   `diffCursor`, or the log's `logCursor`.
3. **Recording is done by the gestures.** `recordJump` is called by `navigateTo`,
   `openFileInProject`, `openFileFromDiff`, `visitCounterpart`, `visitGrepHit`, Swiper's
   accept (with the place where the search *started*, since the cursor has already moved)
   and the buffer commands. It is not called by `visitFile` or `showBuffer`, which they
   all share, so going back and forth can reuse those without recording the place it's
   leaving.
4. **Going.** `visitPlace` selects the window already showing the file
   (`windowShowing`, `placeCursor`), or calls `visitFile`. For the diff and the log it
   calls `showDiff` with `moveDiffCursor`, or `showBuffer("log")` with `moveLogCursor`.
5. **Clearing.** `applyComparison` clears the history when the comparison changes, or
   when its revision does.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The store | [`src/state/history.ts:69`](../../src/state/history.ts#L69) | `useHistoryStore`, `Place`, `samePlace`, `MAX_DEPTH` |
| Where you are, recording | [`src/lib/jumps.ts:12`](../../src/lib/jumps.ts#L12) | `currentPlace`, `recordJump` |
| Back and forward | [`src/lib/history.ts:44`](../../src/lib/history.ts#L44) | `goBack`, `goForward`, `visitPlace` |
| Clearing | [`src/lib/open-repo.ts:34`](../../src/lib/open-repo.ts#L34) | `applyComparison` |

## Code

Going back to a file another window already shows
([`src/lib/history.ts:17`](../../src/lib/history.ts#L17)):

```ts
function visitPlace(place: Place): void {
  switch (place.kind) {
    case "file": {
      const ws = useWindowStore.getState();
      const open = findFileBuffer(place.choice.source, place.path);
      const elsewhere =
        open && ws.shown[ws.selected] !== open.id ? windowShowing(ws, open.id) : null;
      if (open && elsewhere != null) {
        placeCursor(elsewhere, open.id, place.line, place.col);
        selectWindow(elsewhere);
      } else {
        visitFile(place.path, place.choice, { line: place.line, col: place.col });
      }
      return;
    }
    // …
  }
}
```

## Decisions

- **One history, Emacs 29 style.** Vim's own jump list (`C-o` / `C-i`) anchors marks in
  a document the viewer replaces on every file open, so it can't follow a jump across
  files, the diff and the log. A global back/forward can.
- **The gestures record, the primitives don't.** Recording in `visitFile` would also
  record every step `M-,` itself takes, which would make the history walk in circles.
- **Record in `navigateTo`, not `gotoDefinitionAt`.** A dismissed picker leaves no trace.
- **Small moves are skipped.** A history of every `j` is useless.

## Tests

`tests/navigation.ts` (`npm run test:navigation`): jump history deduplicates a line but
keeps the same path at different revisions; round-trips, and a new jump clears forward
history; no-op jumps are skipped and retained places are bounded; going back reuses the
originating file's window and restores its cursor. `tests/grep.tsx` and
`tests/previews.tsx` check that accepting a result records one jump, from where the
search started.

## To change

- **How many places are kept:** `MAX_DEPTH` in `state/history.ts`.
- **A new kind of place:** a `Place` variant, a `samePlace` case, a `currentPlace` case
  and a `visitPlace` case.
- **A gesture that should be recorded:** call `recordJump()` before moving.

## See also

- [Windows and buffers](windows-and-buffers.md): `C-x ←` / `C-x →`, the per-window
  buffer history. It's a different history, with buffers instead of places.
- [Cross-references](cross-references.md): the jumps most often taken back.
