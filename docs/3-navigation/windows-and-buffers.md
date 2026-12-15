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
  already shows the file if one does. When the windows you left weren't the project's (the
  diff with a file beside it), `M-x project` and `C-x C-j` still end in the project buffer:
  the main window shows the file.
- **The keyboard is always somewhere a key works.** When the minibuffer or a picker
  closes, however it closes (a command, `C-g`, an `M-x` command with nothing to do, such as
  `other-window` saying `No other window`), the selected window's buffer takes the keyboard
  back. The [file tree](../2-project/file-tree.md) holds it only while it is on screen:
  `C-x 0` from the tree, closing the main window, leaves the keyboard with the window that
  remains. "No file open" only ever shows in the main window, beside the tree, so a split,
  `C-x ←`, `q` or `C-x k` in another window never lands there.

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
   lives only outside project mode: back in project mode any other way, it is dropped. A
   stash taken outside project mode (help from the diff with a file beside it) isn't the
   project's, so `showProject` then shows the file in the main window, as when there is
   nothing to bring back.
7. **Where a plain open goes.** `targetWindow()`: the selected window when it shows the
   project buffer or a file, else the main window (the first in the layout).
8. **Who has the keyboard.** The state says which buffer has it (`hasKeyboard`,
   `treeFocused`); each buffer puts the DOM focus on its own element through
   `useKeyboardFocus` while it does and no minibuffer or picker is open (`modalDepth`):
   when it gets the keyboard, when `requestFocus` asks, and when the last minibuffer or
   picker closes. Closing one removes the element that had the keyboard, so this last
   case is what keeps it off `<body>` whether or not the command that closed it asked. A
   file's `FileView` does the same with its editor.
9. **The tree only while it is on screen.** A store subscription clears `treeFocused`
   whenever project mode ends, and `focusTree` does nothing outside it. "No file open"
   (`project`) belongs to the main window: `fitsWindow` keeps it out of `stepBuffer` and
   `quitWindow` elsewhere, `otherBuffer` never gives it to a split, and `forget` closes a
   window it would otherwise fall back to. If it shows elsewhere anyway (a picker's
   temporary preview window), `NoFileOpen` holds the keyboard itself.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Buffers and the layout | [`src/state/windows.ts:12`](../../src/state/windows.ts#L12) | `BufferKey`, `Layout`, `Stash`, `useWindowStore`, `activeBuffer`, `inProjectMode` |
| Showing and reusing | [`src/lib/windows.ts:35`](../../src/lib/windows.ts#L35) | `display`, `selectWindow`, `targetWindow` |
| Bringing the project back | [`src/lib/windows.ts:60`](../../src/lib/windows.ts#L60) | `bringBackProject`, `showProject` |
| The other window | [`src/lib/windows.ts:105`](../../src/lib/windows.ts#L105) | `otherWindowFor` |
| Splitting and closing | [`src/lib/windows.ts:138`](../../src/lib/windows.ts#L138) | `splitWindow`, `deleteWindow`, `deleteOtherWindows`, `otherWindow`, `windmove` |
| Switching buffers | [`src/lib/buffers.ts:52`](../../src/lib/buffers.ts#L52) | `showBuffer`, `showDiff`, `quitFile`, `quitWindow`, `killCurrentBuffer` |
| Back and forward | [`src/lib/buffers.ts:175`](../../src/lib/buffers.ts#L175) | `stepBuffer` |
| Buffer names | [`src/lib/buffers.ts:228`](../../src/lib/buffers.ts#L228) | `bufferNames` |
| Placing windows | [`src/components/Window.tsx:208`](../../src/components/Window.tsx#L208) | `WindowArea`, `Window` |
| Moving single-cursor buffers | [`src/components/Window.tsx:52`](../../src/components/Window.tsx#L52) | `BufferSlot` |
| The frame | [`src/components/AppShell.tsx:149`](../../src/components/AppShell.tsx#L149) | `Frame` |
| Who has the keyboard | [`src/components/useKeyboardFocus.ts:12`](../../src/components/useKeyboardFocus.ts#L12) | `useKeyboardFocus` |
| The tree only on screen | [`src/state/windows.ts:418`](../../src/state/windows.ts#L418) | the `treeFocused` subscription, `fitsWindow`; `focusTree` in `lib/windows.ts`; `NoFileOpen` in `Window.tsx` |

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

Taking the keyboard back ([`src/components/useKeyboardFocus.ts:12`](../../src/components/useKeyboardFocus.ts#L12)):

```ts
export function useKeyboardFocus(ref: RefObject<HTMLElement | null>, wants: boolean): void {
  const modalOpen = useUIStore((s) => s.modalDepth > 0);
  const focusRequest = useUIStore((s) => s.focusRequest);
  useEffect(() => {
    if (wants && !modalOpen) ref.current?.focus({ preventScroll: true });
  }, [wants, modalOpen, focusRequest, ref]);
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
- **The keyboard follows the state, not each command.** `M-x` closes the minibuffer
  before running a command, and many commands then hand the keyboard back
  (`requestFocus`) only when they do something; one with nothing to do (`No other
  window`, `Nowhere further back`) left it on `<body>`, where only a click got it back.
  Making every such path remember was turned down: there are dozens and the next command
  would forget. Instead whatever has the keyboard takes it back whenever the last
  minibuffer or picker closes, as files always did.
- **The tree only where you can see it.** `treeFocused` outliving project mode meant no
  window took the keyboard and focus went to a hidden tree, which even `M-x C-g` couldn't
  undo; so the state can't say the tree has it while the tree isn't shown, and "no file
  open", which hands the keyboard to the tree, stays in the main window.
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
window cycling includes the tree; the tree lets go of the keyboard when project mode ends
under it and takes it only while on screen; no file open stays in the main window (back,
split, quit and kill never put it beside); `M-x project` and `C-x C-j` end in the project
buffer even when the frame was taken beside a file.

`tests/focus.tsx` (`npm run test:focus`) mounts the app and checks where the DOM focus
actually is: the diff, the log, help and the tree take the keyboard back after an `M-x`
command with nothing to do, and after a minibuffer closed any other way, as does the
start screen; `C-x 0` from the tree, `C-x ←` beside the diff and a split each leave the
keyboard in the selected window; no file open without the tree beside it holds the
keyboard itself.

## To change

- **What a split shows:** `splitFor` and `otherBuffer` in `lib/windows.ts`.
- **What takes the frame:** `isFrameKey` in `state/windows.ts` and `showBuffer`.

## See also

- [Picker previews](picker-previews.md): `C-x b` shows candidates as you choose.
- [Jump history](jump-history.md): `M-,` across windows.
- [The project buffer](../2-project/README.md): files as buffers.
