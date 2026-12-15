# The README demo

> The animation in the README is recorded, not captured by hand: a script drives the
> real frontend, key by key, against the real backend and a generated repository, with
> each key captioned. Re-record it after any UI change it shows.

## What happens

- **The film.** The commits an agent's branch added. Enter one, mark a file and a hunk
  reviewed, select the buggy lines and leave a note on them, open the file, search with
  Vim, go to a definition and back, return to the commits with the progress kept, and
  export the notes as Markdown.
- **Recording:**

  ```bash
  node scripts/record-demo.mjs        # needs cargo, chromium (or CHROME_BIN) and ffmpeg
  ```

  It writes `docs/images/demo.gif` (what the README shows) and `docs/images/demo.mp4`.
  `--out <dir>` writes them somewhere else, and `--frames <dir>` keeps the stills.
  Nothing outside a temporary folder and the outputs is written.
- **Check the result before committing.** A changed default (a fold, a key, a label)
  shows up in the film first.

## How it works

1. **The repository.** `scripts/make-demo-repo.sh <dir>` makes a small TypeScript
   checkout service on `master`, and an agent's branch, checked out and clean, that adds
   discount codes in three commits, with a bug worth a note.
2. **The backend.** `src-tauri/src/demo_bridge.rs` (test-only, never shipped) serves the
   Tauri commands over loopback HTTP: `POST /` with `{"cmd", "args"}`, answering
   `{"ok": value}` or `{"err": message}`, until `__shutdown`. It serves the commands a
   review needs, not the ones that need the app's own state (recent repositories,
   project discovery, repository search). The recorder starts it with
   `REVIEW_ME_DEMO_PORT=… cargo test --lib demo_bridge -- --ignored`.
3. **The frontend.** The real app runs from Vite in headless Chromium, with `invoke`
   routed to the bridge, and is driven over the DevTools protocol.
4. **The storyline** is `scene()`: each `rec.step(keys, caption)` presses keys, shows
   them with a caption, and holds a still for as long as it takes to read.
5. **Encoding.** ffmpeg joins the stills at their own durations into an MP4, and into a
   GIF with one palette for the whole film.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The recorder | [`scripts/record-demo.mjs:342`](../../scripts/record-demo.mjs#L342) | `scene` |
| The repository | [`scripts/make-demo-repo.sh`](../../scripts/make-demo-repo.sh) | |
| The backend over HTTP | [`src-tauri/src/demo_bridge.rs`](../../src-tauri/src/demo_bridge.rs) | |
| The output | [`docs/images/`](../images/) | `demo.gif`, `demo.mp4` |

## Code

The film's opening steps
([`scripts/record-demo.mjs:342`](../../scripts/record-demo.mjs#L342)):

```js
async function scene(rec, page, repo) {
  await caption(page, "", "The commits an agent's branch added");
  await rec.settle(20);
  await rec.still(2);
  await rec.step("j", "next commit", { before: 0.5, after: 0.5 });
  await rec.step("RET", "review this commit", { wait: 500, after: 1.6 });
  // …
}
```

## Decisions

- **Recorded, so it can be redone.** A hand-made capture goes stale with the first UI
  change, and nobody redoes it.
- **The real app, the real backend.** A mock would show what the mock does; the bridge
  shows what review-me does to a real repository.
- **Captions for every key.** The film shows a keyboard-driven tool, and the keys are the
  point.

## To change

- **The story:** `scene()` in `record-demo.mjs`.
- **The repository it reviews:** `make-demo-repo.sh`.
- **A command the story needs:** add it to `demo_bridge.rs`'s dispatch.

## See also

- [Releasing](releasing.md): what else ships with a release.
- [Reviewing changes](../1-reviewing/README.md): the loop the film shows.
