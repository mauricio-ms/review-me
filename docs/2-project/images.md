# Images

> An image opens as a picture, not as bytes or markup. A changed image shows before and
> after side by side, at one scale, so a change of size shows too. An SVG is a picture
> that `C-c C-c` turns into its source and back.

## What happens

- **Raster images** (png, jpeg, gif, webp, avif, bmp, ico, apng) open as pictures, read
  from the buffer's revision, fitted to the window on a checkerboard so transparency
  shows (a small one, such as an icon, is enlarged only by whole multiples, so its pixels
  stay square), and captioned with their size in pixels and bytes. The diff buffer lists
  a changed image as a binary file; `RET` there opens this view.
- **Before and after.** When the buffer reads the comparison's new side of a modified or
  renamed image, the picture before the change shows beside it, read from the old side
  (the old path, for a rename), labelled with the revision it came from. Both share the
  smaller of their two scales.
- **SVG** shows as a picture too. **`C-c C-c`** (`M-x image-toggle-display`, as Emacs's
  image-mode) switches it to its source text, where every line-anchored command works, and
  back. A [grep](../3-navigation/repository-search.md) or [xref](../3-navigation/cross-references.md)
  preview at a line shows the source.
- **The review keys take the whole file.** `r`, `!`, `u` and `x` review, flag, unmark and
  resolve the flags of the image; keys about lines (`] c`, `M-g g`…) say `An image has no lines for that`.
- **`] f` / `[ f`** walk changed images along with text files; other binary files are
  skipped.
- **Failures say why**: an image over 32 MiB, missing, or undecodable shows the reason as
  text, and the other side still shows.
- Pictures are drawn through `<img>`, which runs no script and fetches nothing, so a
  repository's SVG can't reach out of the app.

**Try it:** `./scripts/make-image-sample.sh` creates `sample-images/` (in
`$REVIEW_ME_SAMPLES` when set, else the project root): a branch that changes its pictures
in every way a change can, with a README listing what to check.

## How it works

1. **Reading.** `readContent` sends a raster path (`rasterImageMime`) to `read_image`,
   which reads the raw bytes on a blocking worker (`revision::read_image`, at most
   `MAX_IMAGE_BYTES`, with the same repository boundary as `read_file`) and returns a
   `tauri::ipc::Response`, so the bytes arrive as an `ArrayBuffer`, not a JSON array.
   `readPicture` turns them into a data URL kept in `FileBuffer.image`, with `content`
   `""`. A failed read leaves `image` unset and the reason in `content`.
2. **SVG stays text.** It is read like any file; `svgPicture` draws it from `content`.
   The toggle uses the same per-buffer `rawMarkup` set as [Markdown](markdown.md).
3. **Showing.** When the buffer has a picture (and isn't in `rawMarkup`), `FileView`
   renders `ImageView` instead of the editor, and drops its CodeMirror view
   (`registerFileView(…, null)`) so no command reads a destroyed one.
4. **The old side.** `pictureChange` names it when the buffer reads the new side;
   `ImageView`'s `useBefore` reads it, keyed by repository, revision and path, and drops a
   late reply once the comparison names another.
5. **Keys.** `ImageView` dispatches the `viewer` keymap itself; its handlers mark the whole
   file and refuse the line keys.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Which files, and fitting | [`src/lib/images.ts:36`](../../src/lib/images.ts#L36) | `rasterImageMime`, `isSvgPath`, `isImagePath`, `fitScale`, `formatBytes` |
| Reading a picture | [`src/lib/images.ts:73`](../../src/lib/images.ts#L73) | `readPicture`, `svgPicture`, `Picture` |
| Before and after | [`src/lib/images.ts:125`](../../src/lib/images.ts#L125) | `pictureChange`, `PictureChange` |
| The SVG toggle | [`src/lib/images.ts:151`](../../src/lib/images.ts#L151) | `toggleImageDisplay` |
| The picture view | [`src/components/ImageView.tsx:170`](../../src/components/ImageView.tsx#L170) | `ImageView`, `Pane`, `useBefore` |
| The command | [`src-tauri/src/commands.rs:301`](../../src-tauri/src/commands.rs#L301) | `read_image`, `read_image_bytes` |
| Bounded byte reads | [`src-tauri/src/revision.rs:50`](../../src-tauri/src/revision.rs#L50) | `MAX_IMAGE_BYTES`, `read_image`, `read_bytes` |

## Code

The bytes cross IPC as they are
([`src-tauri/src/commands.rs:301`](../../src-tauri/src/commands.rs#L301)):

```rust
#[tauri::command]
pub async fn read_image(
    repo: String,
    source: ProjectSource,
    path: String,
) -> AppResult<tauri::ipc::Response> {
    let bytes = tauri::async_runtime::spawn_blocking(move || read_image_bytes(repo, source, path))
        .await
        .map_err(|e| crate::error::AppError::Repo(format!("image read failed: {e}")))??;
    Ok(tauri::ipc::Response::new(bytes))
}
```

Where the image was before the change
([`src/lib/images.ts:125`](../../src/lib/images.ts#L125)):

```ts
const base = baseSource(diff.comparison);
if (sameSource(source, ambientSource(diff.comparison).source)) {
  if (file.status === "deleted") return null;
  const before =
    file.status === "added" || sameSource(base.source, source)
      ? null
      : { path: file.oldPath ?? file.path, choice: base };
  return { file, before };
}
```

## Decisions

- **Show the picture.** A binary diff says only "binary"; a reviewer needs to see the
  image, and its previous version beside it.
- **One scale for both.** Fitting each separately would hide that the image changed size.
- **Whole multiples for raster.** Pixel art and icons stay crisp when enlarged.
- **`<img>` only.** An SVG can carry script and remote references; `<img>` runs neither.
- **SVG keeps its text.** Its source is a diff like any other, so the line-anchored
  review stays one toggle away.

## Tests

- `tests/images.tsx` (`npm run test:images`): paths by extension and whole-multiple
  fitting; a picture's change knows its old side; a raster image is read as bytes at the
  buffer's revision; a changed image shows the picture before it; read and decode failures
  say why; a late old-side read never replaces the current one; a working-tree image is
  re-read on refresh; review keys take the whole file; the SVG toggle.
- `src-tauri/src/revision.rs`: `images_read_as_raw_bytes_from_the_worktree_and_from_a_revision`,
  `byte_reads_are_refused_past_their_limit_on_both_sides`,
  `image_reads_keep_the_repository_boundary_and_the_revision`,
  `image_reads_follow_internal_symlinks_and_refuse_external_ones`.
- `src-tauri/src/commands_tests.rs`: `image_reads_open_the_repository_and_read_each_side_of_a_change`.

## To change

- **A new raster format:** add its extension and MIME type to `RASTER` in `lib/images.ts`.
- **The size limit:** `MAX_IMAGE_BYTES` in `revision.rs`.

## See also

- [The file viewer](file-viewer.md): what a picture replaces.
- [Marks](../1-reviewing/marks.md): whole-file marks, as for any binary file.
