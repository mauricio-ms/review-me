# Windows and buffers

> Emacs's model: the app is a frame divided into windows, and each window shows a buffer:
> the diff, the commits buffer, help, or a file. Split the frame to read a test beside its
> code or the diff beside the whole file; switch, walk back and close buffers with the
> keys Emacs uses.

## What happens

- **Buffers.** `diff`, `log` (the commits buffer), `help`, the project buffer (the
  [file tree](../2-project/file-tree.md) plus "no file open"), and **every open file**,
  each a buffer of its own. The diff, the log and help hold one cursor each, so each shows
  in one window at most; showing one that another window has selects that window instead.
  A file can be in two windows, each with its own cursor.
- **`C-x b`** switches the selected window to any buffer: most recently shown first, so
  `RET` alone goes back to the one you came from. Open files are named Emacs-uniquify
  style: `Item.java<model>` beside `Item.java<catalog>`, `Item.java<9fceb02>` for the same
  path at another revision. The candidates [preview](picker-previews.md) as you move.
- **`C-x k`** closes the selected window's file. **`C-x ←` / `C-x →`** walk back and
  forward through what this window showed, any buffer; once its own history runs out,
  back goes on through the recently shown buffers. `←` / `→` alone keep going.
- **Splitting.** `C-x 3` splits side by side, `C-x 2` stacked; a file shows in both halves
  at the same place, and the diff, log or help (which can't be shown twice) leave the new
  half the most recent buffer not on screen. `C-x 0` closes this window, `C-x 1` every
  other one. Drag a boundary to resize.
- **Moving.** `C-x o` cycles through the windows (the file tree first, in project mode;
  with one window and the tree hidden, it brings the tree back). `C-w h`/`j`/`k`/`l` moves
  left/down/up/right by screen position; left of the first window is the tree. The
  selected window wears an amber top edge when there are several, and a click anywhere in
  a window selects it.
- **The other window.** The `C-x 4` keys show something without leaving the window you're
  in: `C-x 4 .` a definition, `C-x 4 t` the [test or code](test-and-code.md), `C-x 4 C-f`
  a found file, `C-x 4 b` a file buffer. So do `o` in the diff, the log and the tree, and
  `C-o` in the diff (which shows without selecting). The other window is one already
  showing that buffer, else the next window, else a new one split off to the right. So
  from `OrderServiceTest.java`, `C-x 4 .` on `OrderService` puts the class beside the
  test, and `C-x 4 t` from the class goes back to the test's window.
- **`q`** goes back. In a file, back to the diff; in a window split off to show something,
  that window closes. In help, back to what the window showed before.
- **The diff, the log and help take the whole frame** when switched to from your files
  (`q`, `M-x diff`, `C-x b diff`, `C-x g`, `M-,`, entering a commit), as magit's status
  does, and **your windows wait for you**: any way back to a file (`M-x project`, `RET` on
  a file, `C-x b`, `M-,`, `C-x ←`) restores them as you left them, going to the window that
  already shows the file if one does.

## How it works

1. **The layout** (`useWindowStore.layout`) is a tree of `split`s (`row` side by side,
   `column` stacked, a draggable `ratio`) over window ids. `WindowArea` places every window
   absolutely by its tile instead of nesting them, so a split or a close never remounts
   the others.
2. **What each window shows**: `shown`, plus `prev` (what it showed before, where `q` and
   `C-x ←` go), `ahead` (where `C-x →` goes), the `selected` window, `treeFocused`, and
   `recent` (`C-x b`'s order). Which kind of buffer has the keyboard (`activeBuffer`) is
   derived, never stored.
3. **Single-cursor buffers are portals.** `DiffBuffer`, `LogBuffer` and `HelpBuffer` are
   rendered once, into persistent host elements that `BufferSlot` moves into whichever
   window shows them, carrying scroll offsets and focus across the move, so their
   cursor, folds and scroll survive. A file renders a `FileView` per window.
4. **Every switch** goes through `lib/buffers.ts` (`showBuffer`, `openHelp`, `quitWindow`,
   `quitFile`, `killCurrentBuffer`, `stepBuffer`), every window operation through
   `lib/windows.ts` (`display`, `otherWindowFor`, `splitWindow`, `deleteWindow`,
   `windmove`, `otherWindow`).
5. **Reuse.** `display` shows a buffer in a window, unless it is single-cursor and already
   on screen, in which case that window is selected (Emacs's reuse-window).
6. **Taking the frame.** `showBuffer` of `diff`, `log` or `help` with several windows calls
   `takeFrame`, which stashes the layout, what each window showed and the selection
   (`Stash`). `bringBackProject` restores it through `unstash` when you go back to a file
   or the project buffer; files killed meanwhile leave their windows (`forget`). The stash
   lives only outside project mode: back in project mode any other way, it is dropped.
7. **Where a plain open goes.** `targetWindow()`: the selected window when it shows the
   project buffer or a file, else the main window (the first in the layout).

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Buffers and the layout | [`src/state/windows.ts:12`](../../src/state/windows.ts#L12) | `BufferKey`, `Layout`, `Stash`, `useWindowStore`, `activeBuffer`, `inProjectMode` |
| Showing and reusing | [`src/lib/windows.ts:35`](../../src/lib/windows.ts#L35) | `display`, `selectWindow`, `targetWindow` |
| Bringing the project back | [`src/lib/windows.ts:60`](../../src/lib/windows.ts#L60) | `bringBackProject` |
| The other window | [`src/lib/windows.ts:105`](../../src/lib/windows.ts#L105) | `otherWindowFor` |
| Splitting and closing | [`src/lib/windows.ts:137`](../../src/lib/windows.ts#L137) | `splitWindow`, `deleteWindow`, `deleteOtherWindows`, `otherWindow`, `windmove` |
| Switching buffers | [`src/lib/buffers.ts:51`](../../src/lib/buffers.ts#L51) | `showBuffer`, `showDiff`, `quitFile`, `quitWindow`, `killCurrentBuffer` |
| Back and forward | [`src/lib/buffers.ts:174`](../../src/lib/buffers.ts#L174) | `stepBuffer` |
| Buffer names | [`src/lib/buffers.ts:226`](../../src/lib/buffers.ts#L226) | `bufferNames` |
| Placing windows | [`src/components/Window.tsx:200`](../../src/components/Window.tsx#L200) | `WindowArea`, `Window` |
| Moving single-cursor buffers | [`src/components/Window.tsx:49`](../../src/components/Window.tsx#L49) | `BufferSlot` |
| The frame | [`src/components/AppShell.tsx:149`](../../src/components/AppShell.tsx#L149) | `Frame` |

## Code

"The other window" ([`src/lib/windows.ts:105`](../../src/lib/windows.ts#L105)):

```ts
export function otherWindowFor(key: BufferKey, from: WindowId): WindowId {
  const ws = useWindowStore.getState();
  // The diff can't be in two windows: "the diff, in the other window" from the diff is
  // just the diff.
  if (isSingleton(key) && ws.shown[from] === key) return from;
  const showing = windowShowing(ws, key, from);
  if (showing != null) return showing;
  const order = windowOrder(ws.layout);
  if (order.length > 1) return order[(order.indexOf(from) + 1) % order.length];
  return splitFor(from, "row", key);
}
```

The diff, the log and help take the frame and stash the windows
([`src/lib/buffers.ts:51`](../../src/lib/buffers.ts#L51)):

```ts
if (isFrameKey(key) && !options.other && windowOrder(ws.layout).length > 1) {
  const win = key === "diff" ? mainWindow(ws) : ws.selected;
  ws.setPreview(null);
  if (inProjectMode(ws)) ws.setProjectPane(ws.treeFocused ? "tree" : "viewer");
  // Switching between application buffers must keep the original project stash.
  if (ws.stash) {
    ws.keepOnly(win);
    display(key, win, options.select ?? true);
  } else {
    ws.takeFrame(win, key);
    useUIStore.getState().requestFocus();
  }
  return;
}
```

## Decisions

- **Emacs's windows, not tabs.** Reviewing is reading two things at once: a test and its
  code, the diff and the file. Splits put them side by side with one key.
- **One cursor per list buffer.** The diff and the log are long lists with folds; showing
  one twice would mean two cursors over one review. Moving the one instance between
  windows keeps its state.
- **Absolute tiles.** Nesting windows in split containers would remount editors on every
  split and close, losing their cursors and scroll.
- **The diff takes the frame.** As magit's status: the review list wants the width, and
  your reading layout is kept to come back to.
- **Kill files, don't keep them forever.** A file from a review that is over is closed when
  the comparison changes (see [the project buffer](../2-project/README.md)).

## Tests

`tests/navigation.ts` (`npm run test:navigation`): a split file keeps its selection and
starts the other view at the same cursor; single-cursor buffers reuse their window; the
other window is an existing file's window, then the next window, then a new split;
closing a nested window selects its neighbour; the last window can't be closed; the diff
takes the frame and returning restores layout, selection and tree focus; a killed file
doesn't come back with the layout; buffer back/forward round-trips; `q` in help forgets
help; a secondary file's `q` closes its window; killing a buffer clears window histories;
window cycling includes the tree.

## To change

- **What a split shows:** `splitFor` and `otherBuffer` in `lib/windows.ts`.
- **What takes the frame:** `isFrameKey` in `state/windows.ts` and `showBuffer`.

## See also

- [Picker previews](picker-previews.md): `C-x b` shows candidates as you choose.
- [Jump history](jump-history.md): `M-,` across windows.
- [The project buffer](../2-project/README.md): files as buffers.
