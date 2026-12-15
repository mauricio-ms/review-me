# Yanking

> Vim's `y` copies source to the system clipboard in both views. In the file viewer, Vim
> itself works out the range (`yy`, `3yy`, `yiw`, visual `y`). In the diff, `y` copies
> the code lines under the cursor or the selection, without the `+` / `−` gutters,
> ready to paste into a note or a chat with the agent.

## What happens

- **In the file viewer**, `yy`, `3yy`, `y` + any motion or text object (`yw`, `yiw`,
  `y}`), and `y` in visual mode copy what Vim would yank. Registers, counts and the
  cursor behave exactly as in Vim. `"_y` (the black hole register) yanks privately and
  doesn't touch the system clipboard.
- **In the diff**, `yy` copies the source line at the cursor and `3yy` three lines.
  `y j`, `y k`, `y G`, `y g g`, `y ] h` and the like copy through a row motion. Counts
  go before the operator and the motion and multiply: `2y3j` copies down through the
  sixth row below. `v` … `y` copies the selection and returns to its first row. Only code is
  copied: no gutters, file headers or hunk headers. Removed lines copy as they were.
  Whitespace, blank lines and Unicode are kept.
- **One file at a time.** A diff yank that crosses into another file says "Select lines
  within one file" and leaves the clipboard alone. Counts stop at the file's end and skip
  folded hunks. Rows scrolled out of sight are still copied.
- **Markdown copies the source**, not the rendered text.
- The echo area says "Yanked 3 lines" or "Yanked selection". A failed write says why
  ("Could not yank: …"), and later yanks still work.
- A half-typed `y` cancels with `ESC`, `C-g`, an unrelated key or a focus change, without
  writing anything. In Vim insert mode, `y` is just a letter.
- The note and commit editors keep Vim's normal yank, which doesn't write to the system
  clipboard.

## How it works

1. **The viewer redefines Vim's `yank` operator** (`defineYank`), so Vim computes the
   range from motions, counts, text objects and visual mode, and fills its registers as
   usual. Operators are global in codemirror-vim, so only views that load the
   `clipboardYank` plugin (registered in a `WeakSet`) also write to the native
   clipboard. Modal editors share the operator and skip that write.
2. **The `+` register** is written by the native writer instead of
   `navigator.clipboard`, which doesn't handle failures.
3. **The diff** reads its keys from the `diff` keymap. `yank-lines` and `yank-motion`
   take a Vim count (`vimSequence`), find the end row over the flattened row list
   (`rows`, mounted or not), and `doYank` joins the `line` rows' content. It also pushes
   the text into Vim's unnamed register, which is shared, so `p` in a note editor pastes
   it.
4. **Writing.** `yankText` queues writes in gesture order through Tauri's clipboard
   plugin. A reply only shows its message if it is still the latest and the repository
   and comparison haven't changed.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The clipboard write | [`src/lib/clipboard.ts:10`](../../src/lib/clipboard.ts#L10) | `yankText` |
| The viewer's operator | [`src/editor/yank.ts:9`](../../src/editor/yank.ts#L9) | `defineYank`, `clipboardYank` |
| The diff's yanks | [`src/components/DiffBuffer.tsx:1268`](../../src/components/DiffBuffer.tsx#L1268) | `doYank`, `yankMotion`, the `yank` / `yank-lines` / `yank-motion` handlers |
| The keys | [`src/lib/keymap.ts:170`](../../src/lib/keymap.ts#L170) | `y`, `y y`, `y {motion}` in the `diff` scope |

## Code

Vim decides the range; only file viewers also write the system clipboard
([`src/editor/yank.ts:14`](../../src/editor/yank.ts#L14)):

```ts
Vim.defineOperator("yank", (cm, args, ranges, oldAnchor) => {
  const vim = cm.state.vim;
  let text = cm.getSelection();
  if (args.linewise && !text.endsWith("\n")) text += "\n";
  const registers = Vim.getRegisterController();
  const enabled = viewers.has(cm);
  // …
  if (enabled && args.registerName !== "_") yankText(text, !!args.linewise);
  // …
});
```

## Decisions

- **Vim's keys, the system clipboard.** Reviewers copy code into notes, chats and
  terminals. Making `y` write the clipboard avoids a separate copy command and the
  `"+` prefix.
- **Let Vim compute the range.** Reimplementing motions and text objects would drift
  from Vim. Redefining only the operator keeps every motion exact.
- **Code only from the diff.** Gutters and headers are what you'd delete after pasting.
- **One file per yank.** Lines from two files pasted together read as one file's code.

## Tests

`tests/yank.tsx` (`npm run test:yank`): diff `yy` on a removed line without gutters;
counted `yy` keeping whitespace, blank lines and Unicode; motion counts and backward
motions; visual `y` exits and returns to the selection's start; `G` / `gg` motions;
hundreds of unmounted rows; headers and cross-file selections leave the clipboard alone;
counts stop at a file boundary and skip folded hunks; prefixes cancel. In the viewer:
`yy` and `3yy` keep registers, cursor and contents; `yw` and `yiw`; multiplied counts;
visual and linewise visual `y`; Markdown source; registers, black hole and `+`;
cancelled operators and insert mode; two windows on one file; native failures, ordered
writes and recovery; a late reply doesn't overwrite a newer repository's echo.

## To change

- **A new diff motion for `y`:** the `yank-motion` entry in `keymap.ts`'s `diff` scope
  and `yankMotion` in `DiffBuffer.tsx`.
- **The echo text:** `yankText` in `lib/clipboard.ts`.

## See also

- [The diff buffer](../1-reviewing/diff-buffer.md): rows, folds and `v` selection.
- [The file viewer](../2-project/file-viewer.md): Vim in the viewer.
