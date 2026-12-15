# Picker previews

> While you move through a picker's candidates, the place under the selection shows in
> the window where it would open: a grep match, a definition, a reference, a buffer in
> `C-x b`. Nothing changes until `RET`; `C-g` puts every window back exactly as it was.

## What happens

- **Grep and xref lists** ([repository search](repository-search.md),
  [references and ambiguous definitions](cross-references.md)) show the selected
  location after a 150 ms rest: the file, scrolled to the line, the line marked and the
  matches highlighted. The input keeps the keyboard.
- **`C-x b`** previews every candidate immediately. An open file shows in the selected
  window; the diff, the log and help show across the whole frame, covering the tree and
  your splits, without changing them.
- **`C-x 4 b`** offers only open file buffers and previews them in the other window. A
  split created only for a preview goes away when you cancel.
- **`RET`** (or a click) accepts: the file opens through the normal path, recording one
  jump for [`M-,`](jump-history.md). **`C-g`** or `ESC` cancels: the covered view comes
  back with its exact cursor, selection and scroll, and nothing is recorded or reordered.
- **Unavailable previews** say why (over 2 MiB, not a regular file, not valid text); you
  can still accept, which opens the file normally.
- A preview never outlives its picker: closing it, opening another, a refresh or a new
  repository ends it, and a read that finishes afterwards is dropped.
- The [file finder](fuzzy-finder.md) doesn't preview yet.

## How it works

1. **A session per picker.** `startPickerPreview` (through the `useFilePreview` hook)
   captures the selected window and the window the result would open in, ends any older
   session, and watches the repository, the diff, the minibuffer request and the xref
   list: when any changes, the session ends.
2. **Moving.** `move(target, delay)` shows a file target after the delay (`0` for
   `C-x b`), or a frame buffer at once (`frame`), and bumps a generation so older reads
   can't land.
3. **A separate view.** The preview is `usePickerPreviewStore.shown`: a `PickerPreview`
   with its window, buffer, position, ranges and error. `Window` keeps the covered view
   mounted and laid out underneath and renders a separate `FileView` with `peek`, which
   never registers as the window's view, tracks positions, asks for occurrences or takes
   focus.
4. **Frame buffers** move their real host into `FrameBufferPreview` and back on cancel,
   so the diff, log or help shown is the live buffer, not a copy.
5. **Reading.** Files not already open are read by `read_preview`: on a blocking worker,
   at most 2 MiB, regular files only, UTF-8 without NUL bytes, never writing anything. A
   session caches up to eight reads by revision and path, so several matches in one file
   share one read.
6. **Accepting.** `finish(true, path)` hands the loaded buffer to the files store (adopting
   it) before the picker navigates, so the file opens without a second read.
7. **The line.** `previewLocation` marks the target source line, kept visible in rendered
   [Markdown](../2-project/markdown.md) too.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The session | [`src/lib/picker-preview.ts:34`](../../src/lib/picker-preview.ts#L34) | `startPickerPreview`, `PreviewTarget`, `PreviewOptions` |
| The hook | [`src/components/useFilePreview.ts:5`](../../src/components/useFilePreview.ts#L5) | `useFilePreview` |
| What is shown | [`src/state/picker-preview.ts:7`](../../src/state/picker-preview.ts#L7) | `PickerPreview`, `usePickerPreviewStore` |
| The peek view | [`src/components/Window.tsx:164`](../../src/components/Window.tsx#L164) | `Window`, `FrameBufferPreview` |
| The marked line | [`src/editor/preview-location.ts:10`](../../src/editor/preview-location.ts#L10) | `previewLocation`, `pickerPreviewLine` |
| Bounded reads | [`src-tauri/src/preview.rs:12`](../../src-tauri/src/preview.rs#L12) | `read`, `MAX_BYTES` |
| The command | [`src-tauri/src/commands.rs:282`](../../src-tauri/src/commands.rs#L282) | `read_preview` |

## Code

A session ends when anything it previews against changes
([`src/lib/picker-preview.ts:56`](../../src/lib/picker-preview.ts#L56)):

```ts
const unsubscribe = useRepoStore.subscribe((now) => {
  if (now.repoPath !== repo.repoPath || now.diff !== repo.diff) {
    finish();
    onInvalidate();
  }
});
const request = useMinibufferStore.getState().request;
const xref = useXrefStore.getState();
const stopMinibuffer = useMinibufferStore.subscribe((now) => {
  if (now.request !== request) finish();
});
const stopXref = useXrefStore.subscribe((now) => {
  if (now.open !== xref.open || now.results !== xref.results) finish();
});
```

## Decisions

- **Look before you jump.** In a list of matches or references, seeing the code is how
  you choose; opening each would fill the buffer list and the jump history.
- **A separate view, not the real one.** Showing the candidate in the window's own editor
  would lose its cursor, selection and scroll; a peek view on top leaves them untouched.
- **Bounded reads.** A preview is passed through quickly; a huge or binary file must not
  stall it.
- **One session, one owner.** A late read from a closed picker must never appear over
  whatever came next.

## Tests

`tests/previews.tsx` (`npm run test:previews`): grep previews the revision's text with
UTF-16 matches; reads are shared and adopted on `RET`, recording the origin once;
cancelling keeps the exact view and selection; an updated query clears the old preview;
references and ambiguous definitions preview and accept; other-window previews remove a
temporary split on cancel; `C-x b` previews files without reads or reordering, and the
diff, log and help across the frame; `C-x 4 b` offers only files; late successes and
failures can't replace newer results; refresh and repository changes close sessions.
`src-tauri/src/preview.rs`: `command_reads_the_requested_revision_without_writing`,
`limits_encodings_and_missing_paths_apply_to_both_sources`,
`rejects_symlinks_directories_and_parent_directory_escapes`.

## To change

- **The delay:** `useFilePreview`'s `delay` argument (150 ms by default).
- **The read limit:** `MAX_BYTES` in `preview.rs`.
- **A picker that previews:** call `useFilePreview` with its selected candidate as a
  `PreviewTarget`, and call the returned `finish(true, path)` before navigating on accept.

## See also

- [The file tree](../2-project/file-tree.md): the tree's own previews, which work
  differently (they open in place).
- [Windows and buffers](windows-and-buffers.md): `C-x b` and the other window.
